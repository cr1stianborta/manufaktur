//! Getting an execution that stopped short moving again, or giving it up.

use super::Runtime;
use crate::git;
use crate::state::{ExecutionRecord, ExecutionStatus};

impl Runtime {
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

    /// Gives up an execution and makes its Beads item ready again.
    pub fn release(&self, id: &str) -> Result<ExecutionRecord, String> {
        let _execution = self.store.lock_execution(id)?;
        let _claims = self.store.lock_claims()?;
        let mut record = self.store.load(id)?;
        if record.status == ExecutionStatus::Cancelled {
            return Err(format!("execution {id} is already released"));
        }
        if let Some(commit) = &record.applied_commit
            && git::is_on_branch(&record.repo, commit)
        {
            return Err(format!(
                "change is on the branch as {commit}; close the item instead"
            ));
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
}
