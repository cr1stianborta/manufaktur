//! Deciding about a candidate patch: verify it, then approve or reject it.

use super::artifact::sha256;
use super::{Runtime, refuse_if_final};
use crate::git;
use crate::sandbox::SandboxRequest;
use crate::state::{
    ApprovalDecision, ExecutionRecord, ExecutionStatus, FileDigest, Rejection,
    VerificationEvidence, now_ms,
};
use std::path::Path;

impl Runtime {
    pub fn verify(
        &self,
        id: &str,
        command: &str,
        args: &[String],
    ) -> Result<ExecutionRecord, String> {
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
        refuse_if_final(&record)?;
        if !matches!(
            record.status,
            ExecutionStatus::AwaitingVerification
                | ExecutionStatus::Verified
                | ExecutionStatus::Approved
        ) {
            return Err(format!(
                "cannot verify execution in state {}",
                record.status
            ));
        }
        let prior_digest = record.artifact_digest.clone();
        let current_digest = self.capture_artifact(&mut record)?;
        if prior_digest.as_deref() != Some(current_digest.as_str()) {
            record.verification = None;
            record.approval = None;
            record.artifact_digest = Some(current_digest.clone());
            if record.status == ExecutionStatus::AwaitingVerification {
                self.store.save(
                    &record,
                    "artifact changed; previous verification and approval invalidated",
                )?;
            } else {
                self.store.transition(
                    &mut record,
                    ExecutionStatus::AwaitingVerification,
                    "artifact changed; previous verification and approval invalidated",
                )?;
            }
        }
        if record.status != ExecutionStatus::AwaitingVerification {
            self.store.transition(
                &mut record,
                ExecutionStatus::AwaitingVerification,
                "verification rerun requested; previous approval/evidence not reused",
            )?;
        }
        let evidence_dir = self.evidence_dir(&record.execution_id)?;
        let stdout = evidence_dir.join("verify.stdout.log");
        let stderr = evidence_dir.join("verify.stderr.log");
        let before = current_digest;
        // The verifier sees the base commit plus the patch and nothing else, so
        // what passes here is exactly what can later be applied.
        let checkout = self.store.root().join("verify").join(&record.execution_id);
        let checked = self
            .prepare_checkout(&record, &checkout, &before)
            .and_then(|_| {
                let files = verifier_files(&checkout, command, args)?;
                let outcome = self.sandbox.execute(&SandboxRequest {
                    workspace: &checkout,
                    program: command,
                    args,
                    task_id: &record.work_item.id,
                    execution_id: &record.execution_id,
                    prompt: "Independent verification of the exact approved candidate artifact.",
                    stdout: &stdout,
                    stderr: &stderr,
                })?;
                Ok((outcome, files, self.checkout_digest(&record, &checkout)?))
            });
        git::remove_worktree(&self.repo, &checkout);
        let (outcome, files, after) = checked?;
        if after != before {
            record.verification = None;
            record.approval = None;
            self.store.save(
                &record,
                "verification modified the artifact; evidence discarded",
            )?;
            return Err(
                "verification changed the artifact; review and verify the new artifact version"
                    .to_owned(),
            );
        }
        record.artifact_digest = Some(before.clone());
        record.verification = Some(VerificationEvidence {
            artifact_digest: before,
            command: command.to_owned(),
            args: args.to_vec(),
            exit_code: outcome.exit_code,
            stdout_path: stdout,
            stderr_path: stderr,
            timestamp_ms: now_ms(),
            files,
        });
        if outcome.success() {
            self.store.transition(
                &mut record,
                ExecutionStatus::Verified,
                "independent verification passed",
            )?;
        } else {
            self.store.transition(
                &mut record,
                ExecutionStatus::Failed,
                "independent verification failed",
            )?;
        }
        Ok(record)
    }

    /// `reviewer` is what the caller declares; it is not authenticated.
    pub fn approve(
        &self,
        id: &str,
        reviewer: &str,
        scope: &str,
    ) -> Result<ExecutionRecord, String> {
        let reviewer = one_line("reviewer", reviewer)?;
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
        if record.status != ExecutionStatus::Verified {
            return Err(format!(
                "approval requires Verified state; current state is {}",
                record.status
            ));
        }
        let prior_digest = record.artifact_digest.clone();
        let digest = self.capture_artifact(&mut record)?;
        if prior_digest.as_deref() != Some(digest.as_str())
            || record
                .verification
                .as_ref()
                .map(|v| v.artifact_digest.as_str())
                != Some(digest.as_str())
        {
            record.artifact_digest = Some(digest);
            record.verification = None;
            record.approval = None;
            self.store.transition(
                &mut record,
                ExecutionStatus::AwaitingVerification,
                "artifact changed after verification; approval refused",
            )?;
            return Err(
                "artifact changed after verification; verification and prior approval invalidated"
                    .to_owned(),
            );
        }
        record.approval = Some(ApprovalDecision {
            artifact_digest: digest,
            reviewer: reviewer.to_owned(),
            scope: scope.to_owned(),
            timestamp_ms: now_ms(),
        });
        self.store.transition(
            &mut record,
            ExecutionStatus::Approved,
            &format!("approved by {reviewer}; scope: {scope}"),
        )?;
        Ok(record)
    }

    /// Refuses a candidate for good and withdraws any approval. The Beads item
    /// stays claimed until the run is released.
    pub fn reject(
        &self,
        id: &str,
        reviewer: &str,
        reason: &str,
    ) -> Result<ExecutionRecord, String> {
        let reviewer = one_line("reviewer", reviewer)?;
        let reason = one_line("reason", reason)?;
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
        refuse_if_final(&record)?;
        if !matches!(
            record.status,
            ExecutionStatus::AwaitingVerification
                | ExecutionStatus::Verified
                | ExecutionStatus::Approved
        ) {
            return Err(format!(
                "cannot reject execution in state {}",
                record.status
            ));
        }
        record.approval = None;
        record.rejection = Some(Rejection {
            artifact_digest: record.artifact_digest.clone(),
            reviewer: reviewer.to_owned(),
            reason: reason.to_owned(),
            timestamp_ms: now_ms(),
        });
        let patch = record.artifact_digest.clone().unwrap_or_default();
        self.store.transition(
            &mut record,
            ExecutionStatus::Rejected,
            &format!("rejected by {reviewer}: {reason} (patch sha256:{patch})"),
        )?;
        Ok(record)
    }
}

/// Text that goes into the journal and commit trailers.
fn one_line<'a>(what: &str, value: &'a str) -> Result<&'a str, String> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(format!("{what} must be non-empty text on one line"));
    }
    Ok(value)
}

/// Digests of the command and of each argument that names a file the sandbox can
/// see.
fn verifier_files(
    checkout: &Path,
    command: &str,
    args: &[String],
) -> Result<Vec<FileDigest>, String> {
    let mut files = Vec::new();
    let program = if command.contains('/') {
        Some(checkout.join(command))
    } else {
        // The sandbox's PATH.
        ["/usr/local/bin", "/usr/bin", "/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(command))
            .find(|path| path.is_file())
    };
    let named = std::iter::once((command, program))
        .chain(args.iter().map(|a| (a.as_str(), Some(checkout.join(a)))));
    for (name, path) in named {
        let Some(path) = path else { continue };
        // The sandbox replaces these directories, so a host file there is not
        // what the verifier would read.
        let hidden = Path::new(name).is_absolute()
            && ["/tmp", "/home", "/root", "/run"]
                .iter()
                .any(|dir| Path::new(name).starts_with(dir));
        if !hidden && path.is_file() {
            files.push(FileDigest {
                path: name.to_owned(),
                sha256: sha256(&path)?,
            });
        }
    }
    Ok(files)
}
