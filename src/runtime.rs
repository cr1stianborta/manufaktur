use crate::beads::{BeadsClient, WorkItem};
use crate::sandbox::{SandboxRunner, expand_agent_args};
use crate::state::{
    ApprovalDecision, ExecutionRecord, ExecutionStatus, ExecutionStore, VerificationEvidence,
    now_ms,
};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Runtime {
    pub store: ExecutionStore,
    pub beads: BeadsClient,
    pub repo: PathBuf,
    pub sandbox: SandboxRunner,
}

impl Runtime {
    pub fn new(
        state_dir: PathBuf,
        repo: PathBuf,
        bd_program: PathBuf,
        timeout_seconds: u64,
    ) -> Self {
        let store = ExecutionStore::new(state_dir.clone());
        let beads = BeadsClient::new(bd_program, &state_dir, &repo);
        Self {
            store,
            beads,
            repo,
            sandbox: SandboxRunner { timeout_seconds },
        }
    }

    pub fn init(&self) -> Result<String, String> {
        self.store.ensure_layout()?;
        let version = self.beads.version()?;
        self.beads.init()?;
        Ok(version)
    }

    pub fn ready(&self) -> Result<Vec<WorkItem>, String> {
        self.beads.ready()
    }

    pub fn create_task(&self, title: &str, description: &str) -> Result<String, String> {
        self.beads.create(title, description)
    }

    pub fn add_dependency(&self, child_id: &str, parent_id: &str) -> Result<(), String> {
        self.beads.add_dependency(child_id, parent_id)
    }

    pub fn run_ready(
        &self,
        agent_program: &str,
        agent_args: Vec<String>,
    ) -> Result<ExecutionRecord, String> {
        let claims = self.store.lock_claims()?;
        let item = self
            .beads
            .ready()?
            .into_iter()
            .next()
            .ok_or_else(|| "no ready Beads work items".to_owned())?;
        let item = self.beads.show(&item.id)?;
        self.start_new(claims, item, agent_program.to_owned(), agent_args)
    }

    pub fn run(
        &self,
        work_item_id: &str,
        agent_program: &str,
        agent_args: Vec<String>,
    ) -> Result<ExecutionRecord, String> {
        self.store.ensure_layout()?;
        let claims = self.store.lock_claims()?;
        let ready = self.beads.ready()?;
        if !ready.iter().any(|item| item.id == work_item_id) {
            return Err(format!("work item {work_item_id} is not currently ready"));
        }
        let item = self.beads.show(work_item_id)?;
        self.start_new(claims, item, agent_program.to_owned(), agent_args)
    }

    pub fn resume(&self, id: &str, assume_stopped: bool) -> Result<ExecutionRecord, String> {
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
        match record.status {
            ExecutionStatus::Running if assume_stopped => {
                self.store.transition(
                    &mut record,
                    ExecutionStatus::Interrupted,
                    "operator confirmed previous process is stopped; marking interrupted",
                )?;
            }
            ExecutionStatus::Running => {
                return Err(
                    "execution still records Running; stop the prior agent, then pass --assume-stopped".to_owned(),
                );
            }
            ExecutionStatus::Interrupted => {}
            other => {
                return Err(format!(
                    "cannot resume execution in state {other}; only Interrupted executions may resume"
                ));
            }
        }
        self.store.transition(
            &mut record,
            ExecutionStatus::Running,
            "fresh agent process started from durable work/runtime state",
        )?;
        self.run_agent(&mut record)
    }

    fn start_new(
        &self,
        claims: File,
        item: WorkItem,
        agent_program: String,
        agent_args: Vec<String>,
    ) -> Result<ExecutionRecord, String> {
        let id = ExecutionStore::new_id();
        let _execution = self.store.lock_execution(&id)?;
        let worktree = self.store.root().join("worktrees").join(&id);
        let now = now_ms();
        let mut record = ExecutionRecord {
            execution_id: id.clone(),
            work_item: item,
            repo: self.repo.clone(),
            worktree: worktree.clone(),
            base_commit: Some(git_line(&self.repo, &["rev-parse", "HEAD"])?),
            status: ExecutionStatus::Created,
            authority_grant: vec![
                "read:task-description".to_owned(),
                "write:task-worktree".to_owned(),
                "network:none".to_owned(),
                "host-environment:none".to_owned(),
            ],
            agent_program,
            agent_args,
            agent_pid: None,
            artifact_digest: None,
            artifact_path: None,
            verification: None,
            approval: None,
            created_at_ms: now,
            updated_at_ms: now,
        };
        self.store.create(&record)?;
        fs::create_dir_all(worktree.parent().unwrap())
            .map_err(|e| format!("cannot create worktree parent: {e}"))?;
        let base = base_commit(&record)?;
        if let Err(error) = git_worktree_add(&self.repo, &worktree, &base) {
            self.store.transition(
                &mut record,
                ExecutionStatus::Failed,
                "checkout preparation failed",
            )?;
            return Err(error);
        }
        self.store.transition(
            &mut record,
            ExecutionStatus::Prepared,
            "isolated checkout created",
        )?;
        if let Err(error) = self.beads.claim(&record.work_item.id) {
            self.store
                .transition(&mut record, ExecutionStatus::Failed, "Beads claim failed")?;
            return Err(error);
        }
        self.store.save(&record, "Beads work item claimed")?;
        drop(claims);
        self.store.transition(
            &mut record,
            ExecutionStatus::Running,
            "launching configured agent in Linux namespace sandbox",
        )?;
        self.run_agent(&mut record)
    }

    fn run_agent(&self, record: &mut ExecutionRecord) -> Result<ExecutionRecord, String> {
        let prompt = task_prompt(&record.work_item);
        let args = expand_agent_args(
            &record.agent_args,
            &record.work_item.id,
            &record.execution_id,
            &prompt,
        );
        let logs = self
            .store
            .root()
            .join("evidence")
            .join(&record.execution_id);
        fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
        let stdout = logs.join("agent.stdout.log");
        let stderr = logs.join("agent.stderr.log");
        let outcome = self.sandbox.execute(
            &record.worktree,
            &record.agent_program,
            &args,
            &record.work_item.id,
            &record.execution_id,
            &prompt,
            &stdout,
            &stderr,
        )?;
        if let Err(error) = self.capture_artifact(record) {
            self.store.transition(
                record,
                ExecutionStatus::Failed,
                &format!("cannot capture artifact: {error}; logs: {}", logs.display()),
            )?;
        } else if outcome.success() {
            self.store.transition(
                record,
                ExecutionStatus::AwaitingVerification,
                &format!("agent exited successfully; logs: {}", logs.display()),
            )?;
        } else {
            self.store.transition(
                record,
                ExecutionStatus::Failed,
                &format!(
                    "agent failed (exit={:?}, signal={:?}); logs: {}",
                    outcome.exit_code,
                    outcome.signal,
                    logs.display()
                ),
            )?;
        }
        Ok(record.clone())
    }

    pub fn verify(
        &self,
        id: &str,
        command: &str,
        args: &[String],
    ) -> Result<ExecutionRecord, String> {
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
        if !matches!(
            record.status,
            ExecutionStatus::AwaitingVerification
                | ExecutionStatus::Verified
                | ExecutionStatus::Approved
                | ExecutionStatus::Rejected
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
        if record.status != ExecutionStatus::AwaitingVerification {
            return Err(format!(
                "cannot run verification from state {}",
                record.status
            ));
        }
        let evidence_dir = self
            .store
            .root()
            .join("evidence")
            .join(&record.execution_id);
        fs::create_dir_all(&evidence_dir).map_err(|e| e.to_string())?;
        let stdout = evidence_dir.join("verify.stdout.log");
        let stderr = evidence_dir.join("verify.stderr.log");
        let before = current_digest;
        // The verifier sees the base commit plus the patch and nothing else, so
        // what passes here is exactly what can later be applied.
        let checkout = self.store.root().join("verify").join(&record.execution_id);
        let checked = self
            .prepare_checkout(&record, &checkout, &before)
            .and_then(|_| {
                let outcome = self.sandbox.execute(
                    &checkout,
                    command,
                    args,
                    &record.work_item.id,
                    &record.execution_id,
                    "Independent verification of the exact approved candidate artifact.",
                    &stdout,
                    &stderr,
                )?;
                Ok((outcome, self.checkout_digest(&record, &checkout)?))
            });
        remove_checkout(&self.repo, &checkout);
        let (outcome, after) = checked?;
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

    pub fn approve(&self, id: &str, scope: &str) -> Result<ExecutionRecord, String> {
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
        let reviewer = std::env::var("USER").unwrap_or_else(|_| "unknown".to_owned());
        record.approval = Some(ApprovalDecision {
            artifact_digest: digest,
            reviewer,
            scope: scope.to_owned(),
            timestamp_ms: now_ms(),
        });
        self.store.transition(
            &mut record,
            ExecutionStatus::Approved,
            "human approved exact artifact version",
        )?;
        Ok(record)
    }

    pub fn close_work_item(&self, id: &str, reason: &str) -> Result<(), String> {
        let _execution = self.store.lock_execution(id)?;
        let mut record = self.store.load(id)?;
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
        self.beads.close(&record.work_item.id, reason)
    }

    /// Gives up an execution and makes its Beads item ready again.
    pub fn release(&self, id: &str) -> Result<ExecutionRecord, String> {
        let _execution = self.store.lock_execution(id)?;
        let _claims = self.store.lock_claims()?;
        let mut record = self.store.load(id)?;
        if record.status == ExecutionStatus::Cancelled {
            return Err(format!("execution {id} is already released"));
        }
        // Reopening on behalf of an old execution would free an item that a
        // newer one holds.
        if let Some(newer) = self.store.list()?.into_iter().find(|other| {
            other.work_item.id == record.work_item.id
                && other.created_at_ms > record.created_at_ms
                && other.status != ExecutionStatus::Cancelled
        }) {
            return Err(format!(
                "work item {} belongs to newer execution {}",
                record.work_item.id, newer.execution_id
            ));
        }
        if self.beads.show(&record.work_item.id)?.status == "closed" {
            return Err(format!(
                "work item {} is closed; there is nothing to release",
                record.work_item.id
            ));
        }
        // Reopen first: if recording the cancellation fails, release can be rerun.
        self.beads.reopen(&record.work_item.id)?;
        self.store.transition(
            &mut record,
            ExecutionStatus::Cancelled,
            "released by operator; Beads item reopened",
        )?;
        Ok(record)
    }

    pub fn status(&self, id: &str) -> Result<ExecutionRecord, String> {
        self.store.load(id)
    }

    fn capture_artifact(&self, record: &mut ExecutionRecord) -> Result<String, String> {
        let artifact_path = self
            .store
            .root()
            .join("artifacts")
            .join(format!("{}.patch", record.execution_id));
        let digest = self.write_patch(record, &record.worktree, &artifact_path)?;
        record.artifact_path = Some(artifact_path);
        record.artifact_digest = Some(digest.clone());
        Ok(digest)
    }

    /// Writes the difference between the base commit and the files in `tree`.
    ///
    /// `tree` is untrusted, so its `.git`, index and HEAD are never read: Git
    /// runs against the main repository's metadata and a private index.
    fn write_patch(
        &self,
        record: &ExecutionRecord,
        tree: &Path,
        out: &Path,
    ) -> Result<String, String> {
        let base = base_commit(record)?;
        let git_dir = git_line(&record.repo, &["rev-parse", "--absolute-git-dir"])?;
        let index = out.with_extension("index");
        let _ = fs::remove_file(&index);
        let git = |args: &[&str]| {
            run_git(
                Command::new("git")
                    .arg(format!("--git-dir={git_dir}"))
                    .arg(format!("--work-tree={}", tree.display()))
                    .args(["-c", "core.hooksPath=/dev/null"])
                    .args(["-c", "core.fsmonitor=false"])
                    .args(args)
                    .env("GIT_INDEX_FILE", &index)
                    .current_dir(tree),
            )
        };
        git(&["read-tree", &base])?;
        git(&["add", "--all"])?;
        let raw = git(&["diff", "--cached", "--raw", &base])?;
        if String::from_utf8_lossy(&raw)
            .lines()
            .any(|line| line.split_whitespace().nth(1) == Some("160000"))
        {
            return Err(
                "candidate adds or changes a nested Git repository, whose files a patch cannot carry"
                    .to_owned(),
            );
        }
        let patch = git(&[
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &base,
        ])?;
        let _ = fs::remove_file(&index);
        let mut file =
            File::create(out).map_err(|e| format!("cannot create patch artifact: {e}"))?;
        file.write_all(&patch)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("cannot persist patch artifact: {e}"))?;
        sha256(out)
    }

    fn checkout_digest(&self, record: &ExecutionRecord, checkout: &Path) -> Result<String, String> {
        self.write_patch(record, checkout, &checkout.with_extension("patch"))
    }

    /// Builds `checkout` from the base commit and the saved patch, and confirms
    /// that it reproduces the expected digest.
    fn prepare_checkout(
        &self,
        record: &ExecutionRecord,
        checkout: &Path,
        digest: &str,
    ) -> Result<(), String> {
        remove_checkout(&record.repo, checkout);
        fs::create_dir_all(checkout.parent().unwrap()).map_err(|e| e.to_string())?;
        git_worktree_add(&record.repo, checkout, &base_commit(record)?)?;
        let patch = record
            .artifact_path
            .as_ref()
            .ok_or_else(|| "execution has no patch artifact".to_owned())?;
        if fs::metadata(patch).map_err(|e| e.to_string())?.len() > 0 {
            run_git(
                Command::new("git")
                    .arg("-C")
                    .arg(checkout)
                    .args(["apply", "--whitespace=nowarn"])
                    .arg(patch),
            )?;
        }
        if self.checkout_digest(record, checkout)? != digest {
            return Err("saved patch does not reproduce the candidate artifact".to_owned());
        }
        Ok(())
    }
}

fn base_commit(record: &ExecutionRecord) -> Result<String, String> {
    record.base_commit.clone().ok_or_else(|| {
        "execution record has no base commit (written by an older version); start a new run"
            .to_owned()
    })
}

fn run_git(command: &mut Command) -> Result<Vec<u8>, String> {
    let output = command
        .output()
        .map_err(|e| format!("cannot invoke git: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "git failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn git_line(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = run_git(Command::new("git").arg("-C").arg(repo).args(args))?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

fn sha256(path: &Path) -> Result<String, String> {
    let hash = Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|e| format!("cannot run sha256sum: {e}"))?;
    if !hash.status.success() {
        return Err(format!(
            "sha256sum failed: {}",
            String::from_utf8_lossy(&hash.stderr)
        ));
    }
    String::from_utf8_lossy(&hash.stdout)
        .split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| "sha256sum returned no digest".to_owned())
}

fn remove_checkout(repo: &Path, checkout: &Path) {
    let removed = run_git(
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["worktree", "remove", "--force"])
            .arg(checkout),
    );
    if removed.is_err() {
        let _ = fs::remove_dir_all(checkout);
    }
}

fn task_prompt(item: &WorkItem) -> String {
    format!(
        "Work item {}: {}\n\nDescription:\n{}\n\nConstraints: make the smallest correct change, add or update tests, do not change the public API unless the task explicitly requires it, and do not mark the Beads item complete. The runtime will independently verify the resulting patch.",
        item.id,
        item.title,
        if item.description.trim().is_empty() {
            "(no description provided)"
        } else {
            &item.description
        }
    )
}

fn git_worktree_add(repo: &Path, worktree: &Path, commit: &str) -> Result<(), String> {
    run_git(
        Command::new("git")
            .arg("-C")
            .arg(repo)
            // --force: reuse a path whose earlier checkout was deleted.
            .args(["worktree", "add", "--force", "--detach"])
            .arg(worktree)
            .arg(commit),
    )
    .map(|_| ())
    .map_err(|e| format!("git worktree add failed: {e}"))
}
