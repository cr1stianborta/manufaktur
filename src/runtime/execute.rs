//! Starting an execution and running its agent.

use super::Runtime;
use super::artifact::base_commit;
use crate::beads::WorkItem;
use crate::git;
use crate::sandbox::{SandboxRequest, expand_agent_args};
use crate::state::{ExecutionRecord, ExecutionStatus, ExecutionStore};
use std::fs::{self, File};

impl Runtime {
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
        let mut record = ExecutionRecord::new(
            id.clone(),
            item,
            self.repo.clone(),
            worktree.clone(),
            git::head(&self.repo)?,
            agent_program,
            agent_args,
        );
        self.store.create(&record)?;
        fs::create_dir_all(worktree.parent().unwrap())
            .map_err(|e| format!("cannot create worktree parent: {e}"))?;
        let base = base_commit(&record)?;
        if let Err(error) = git::add_worktree(&self.repo, &worktree, &base) {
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

    pub(super) fn run_agent(
        &self,
        record: &mut ExecutionRecord,
    ) -> Result<ExecutionRecord, String> {
        let prompt = task_prompt(&record.work_item);
        let args = expand_agent_args(
            &record.agent_args,
            &record.work_item.id,
            &record.execution_id,
            &prompt,
        );
        let logs = self.evidence_dir(&record.execution_id)?;
        let stdout = logs.join("agent.stdout.log");
        let stderr = logs.join("agent.stderr.log");
        let outcome = self.sandbox.execute(&SandboxRequest {
            workspace: &record.worktree,
            program: &record.agent_program,
            args: &args,
            task_id: &record.work_item.id,
            execution_id: &record.execution_id,
            prompt: &prompt,
            stdout: &stdout,
            stderr: &stderr,
        })?;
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
