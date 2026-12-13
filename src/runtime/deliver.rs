//! Getting an approved patch onto the branch and closing its task.

use super::artifact::{base_commit, sha256};
use super::{Runtime, refuse_if_final};
use crate::git;
use crate::state::{
    ApprovalDecision, Closure, ExecutionRecord, ExecutionStatus, VerificationEvidence, now_ms,
};
use std::fs;
use std::process::Command;

impl Runtime {
    /// Commits the approved patch on top of the commit it was verified against,
    /// and fast-forwards the checked-out branch to it. The message names the
    /// work item, execution, patch, verifier files and approver.
    pub fn apply(&self, id: &str) -> Result<ExecutionRecord, String> {
        let _execution = self.store.lock_execution(id)?;
        // Also serialises writes to the branch within this state directory.
        let _claims = self.store.lock_claims()?;
        let mut record = self.store.load(id)?;
        refuse_if_final(&record)?;
        if record.status != ExecutionStatus::Approved {
            return Err(format!(
                "apply requires Approved state; current state is {}",
                record.status
            ));
        }
        let (Some(approval), Some(verification), Some(patch)) = (
            &record.approval,
            &record.verification,
            &record.artifact_path,
        ) else {
            return Err("execution lacks approval, verification or patch".to_owned());
        };
        let digest = sha256(patch)?;
        if digest != approval.artifact_digest || digest != verification.artifact_digest {
            return Err("saved patch is not the approved artifact".to_owned());
        }
        if fs::metadata(patch).map_err(|e| e.to_string())?.len() == 0 {
            return Err("the approved patch is empty; there is nothing to apply".to_owned());
        }
        let base = base_commit(&record)?;
        if git::head(&record.repo)? != base {
            return Err(format!(
                "the branch has moved since this run started from {base}; release it and run again"
            ));
        }
        let index = patch.with_extension("apply-index");
        let _ = fs::remove_file(&index);
        let git = |args: &[&std::ffi::OsStr]| {
            git::run(
                Command::new("git")
                    .arg("-C")
                    .arg(&record.repo)
                    .args(args)
                    .env("GIT_INDEX_FILE", &index),
            )
        };
        git(&["read-tree".as_ref(), base.as_ref()])?;
        git(&[
            "apply".as_ref(),
            "--cached".as_ref(),
            "--whitespace=nowarn".as_ref(),
            patch.as_os_str(),
        ])?;
        let tree = String::from_utf8_lossy(&git(&["write-tree".as_ref()])?)
            .trim()
            .to_owned();
        let _ = fs::remove_file(&index);
        let message = commit_message(&record, approval, verification);
        let commit = git::line(
            &record.repo,
            &["commit-tree", &tree, "-p", &base, "-m", &message],
        )?;
        // Refuses if the branch moved meanwhile or local changes are in the way.
        git::line(&record.repo, &["merge", "--ff-only", "--quiet", &commit])?;
        record.applied_commit = Some(commit.clone());
        record.updated_at_ms = now_ms();
        self.store.save(&record, &format!("applied as {commit}"))?;
        Ok(record)
    }

    /// Closing releases dependent items, so the change has to be on the branch
    /// unless the operator says otherwise.
    pub fn close_work_item(
        &self,
        id: &str,
        reason: &str,
        without_apply: bool,
    ) -> Result<(), String> {
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
        if record.closure.is_some() {
            return Err(format!("execution {id} has already closed its Beads item"));
        }
        if record.status != ExecutionStatus::Approved {
            return Err(format!(
                "explicit Beads closure requires Approved execution; current state is {}",
                record.status
            ));
        }
        let approved_digest = record.approval.as_ref().map(|a| a.artifact_digest.clone());
        let digest = self.capture_artifact(&mut record)?;
        if approved_digest.as_deref() != Some(digest.as_str())
            || record.artifact_digest.as_deref() != Some(digest.as_str())
        {
            record.artifact_digest = Some(digest);
            record.approval = None;
            record.verification = None;
            self.store.transition(
                &mut record,
                ExecutionStatus::AwaitingVerification,
                "artifact changed after approval; approval invalidated and Beads close refused",
            )?;
            return Err(
                "approval does not match the current artifact; refusing to close Beads item"
                    .to_owned(),
            );
        }
        let on_branch = record
            .applied_commit
            .clone()
            .filter(|commit| git::is_on_branch(&record.repo, commit));
        if on_branch.is_none() && !without_apply {
            return Err(
                "the change is not on the current branch; run apply first, or pass \
                 --without-apply to close anyway and release dependent items"
                    .to_owned(),
            );
        }
        self.beads.close(&record.work_item.id, reason)?;
        record.closure = Some(Closure {
            reason: reason.to_owned(),
            timestamp_ms: now_ms(),
        });
        let commit = match on_branch {
            Some(commit) => format!("applied as {commit}"),
            None => "closed without the change on the branch".to_owned(),
        };
        record.updated_at_ms = now_ms();
        self.store
            .save(&record, &format!("Beads item closed: {reason} ({commit})"))
    }
}

fn commit_message(
    record: &ExecutionRecord,
    approval: &ApprovalDecision,
    verification: &VerificationEvidence,
) -> String {
    // One line per field, so that no value can forge another trailer.
    let line = |text: &str| text.replace(char::is_control, " ");
    let mut message = format!(
        "{}\n\nWork-Item: {}\nExecution: {}\nPatch-SHA256: {}\n",
        line(&record.work_item.title),
        line(&record.work_item.id),
        record.execution_id,
        approval.artifact_digest,
    );
    for file in &verification.files {
        message.push_str(&format!(
            "Verified-With: {} sha256:{}\n",
            line(&file.path),
            file.sha256
        ));
    }
    message.push_str(&format!("Approved-By: {}", line(&approval.reviewer)));
    message
}
