//! The execution lifecycle. Each submodule adds the operations for one stage.

mod artifact; // the patch: capture it, rebuild a checkout from it
mod deliver; //  apply, close
mod execute; //  run, run-ready
mod recover; //  resume, release
mod review; //   verify, approve, reject

use crate::beads::{BeadsClient, WorkItem};
use crate::sandbox::SandboxRunner;
use crate::state::{ExecutionRecord, ExecutionStore};
use std::fs;
use std::path::PathBuf;

pub struct Runtime {
    store: ExecutionStore,
    beads: BeadsClient,
    repo: PathBuf,
    sandbox: SandboxRunner,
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

    pub fn status(&self, id: &str) -> Result<ExecutionRecord, String> {
        self.store.load(id)
    }

    /// Where the agent and verifier output of an execution is kept.
    fn evidence_dir(&self, execution_id: &str) -> Result<PathBuf, String> {
        let directory = self.store.root().join("evidence").join(execution_id);
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        Ok(directory)
    }
}

/// An applied or closed execution is history: its evidence must not change.
fn refuse_if_final(record: &ExecutionRecord) -> Result<(), String> {
    if record.applied_commit.is_some() || record.closure.is_some() {
        return Err(format!(
            "execution {} is already applied or closed",
            record.execution_id
        ));
    }
    Ok(())
}
