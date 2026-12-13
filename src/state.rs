use crate::beads::WorkItem;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionStatus {
    Created,
    Prepared,
    Running,
    Interrupted,
    AwaitingVerification,
    Verified,
    AwaitingApproval,
    Approved,
    Rejected,
    Failed,
    Cancelled,
}

impl std::fmt::Display for ExecutionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_value(self).unwrap().as_str().unwrap()
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEvent {
    pub timestamp_ms: u128,
    pub execution_id: String,
    pub status: ExecutionStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationEvidence {
    pub artifact_digest: String,
    pub command: String,
    pub args: Vec<String>,
    pub exit_code: Option<i32>,
    pub stdout_path: PathBuf,
    pub stderr_path: PathBuf,
    pub timestamp_ms: u128,
    /// The command and argument files as they were when verification started.
    /// Files they load in turn are not covered.
    #[serde(default)]
    pub files: Vec<FileDigest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDigest {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Closure {
    pub reason: String,
    pub timestamp_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecision {
    pub artifact_digest: String,
    pub reviewer: String,
    pub scope: String,
    pub timestamp_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rejection {
    /// The patch that was captured when the run was rejected.
    pub artifact_digest: Option<String>,
    pub reviewer: String,
    pub reason: String,
    pub timestamp_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionRecord {
    pub execution_id: String,
    pub work_item: WorkItem,
    pub repo: PathBuf,
    pub worktree: PathBuf,
    /// Commit the run started from. The artifact is always diffed against it.
    #[serde(default)]
    pub base_commit: Option<String>,
    pub status: ExecutionStatus,
    pub authority_grant: Vec<String>,
    pub agent_program: String,
    pub agent_args: Vec<String>,
    pub agent_pid: Option<u32>,
    pub artifact_digest: Option<String>,
    pub artifact_path: Option<PathBuf>,
    pub verification: Option<VerificationEvidence>,
    pub approval: Option<ApprovalDecision>,
    #[serde(default)]
    pub rejection: Option<Rejection>,
    /// Commit made by `apply`.
    #[serde(default)]
    pub applied_commit: Option<String>,
    #[serde(default)]
    pub closure: Option<Closure>,
    pub created_at_ms: u128,
    pub updated_at_ms: u128,
}

pub struct ExecutionStore {
    root: PathBuf,
}

impl ExecutionStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn ensure_layout(&self) -> Result<(), String> {
        fs::create_dir_all(self.root.join("executions"))
            .and_then(|_| fs::create_dir_all(self.root.join("artifacts")))
            .and_then(|_| fs::create_dir_all(self.root.join("evidence")))
            .map_err(|e| format!("cannot create runtime state directory: {e}"))
    }

    pub fn new_id() -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("exec-{nanos:x}-{:x}", std::process::id())
    }

    /// Held around "check ready, then claim" so that one ready item starts at
    /// most one execution. Released when the returned file is dropped.
    pub fn lock_claims(&self) -> Result<File, String> {
        let file = self.lock_file("claims")?;
        file.lock()
            .map_err(|e| format!("cannot lock work claims: {e}"))?;
        Ok(file)
    }

    /// Held for as long as a process is changing an execution. The kernel drops
    /// it if that process dies, so a held lock always means a live operator.
    pub fn lock_execution(&self, id: &str) -> Result<File, String> {
        validate_id(id)?;
        let file = self.lock_file(id)?;
        file.try_lock()
            .map_err(|e| format!("execution {id} is in use by another process ({e})"))?;
        Ok(file)
    }

    fn lock_file(&self, name: &str) -> Result<File, String> {
        let directory = self.root.join("locks");
        fs::create_dir_all(&directory).map_err(|e| format!("cannot create lock directory: {e}"))?;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join(format!("{name}.lock")))
            .map_err(|e| format!("cannot open lock {name}: {e}"))
    }

    pub fn list(&self) -> Result<Vec<ExecutionRecord>, String> {
        let entries = fs::read_dir(self.root.join("executions"))
            .map_err(|e| format!("cannot list executions: {e}"))?;
        let mut records = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                let bytes = fs::read(&path)
                    .map_err(|e| format!("cannot read execution {}: {e}", path.display()))?;
                records.push(
                    serde_json::from_slice(&bytes)
                        .map_err(|e| format!("invalid execution record: {e}"))?,
                );
            }
        }
        Ok(records)
    }

    pub fn create(&self, record: &ExecutionRecord) -> Result<(), String> {
        self.ensure_layout()?;
        if record.status != ExecutionStatus::Created {
            return Err("new executions must start in Created".to_owned());
        }
        self.write_record(record)?;
        self.append_event(record, "execution created")
    }

    pub fn load(&self, id: &str) -> Result<ExecutionRecord, String> {
        validate_id(id)?;
        let path = self.record_path(id);
        let bytes = fs::read(&path)
            .map_err(|e| format!("cannot read execution {}: {e}", path.display()))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("invalid execution record: {e}"))
    }

    pub fn save(&self, record: &ExecutionRecord, detail: &str) -> Result<(), String> {
        self.ensure_layout()?;
        self.write_record(record)?;
        self.append_event(record, detail)
    }

    pub fn transition(
        &self,
        record: &mut ExecutionRecord,
        next: ExecutionStatus,
        detail: &str,
    ) -> Result<(), String> {
        if !is_legal_transition(record.status, next) {
            return Err(format!(
                "illegal execution transition: {} -> {}",
                record.status, next
            ));
        }
        record.status = next;
        record.updated_at_ms = now_ms();
        self.save(record, detail)
    }

    fn write_record(&self, record: &ExecutionRecord) -> Result<(), String> {
        let path = self.record_path(&record.execution_id);
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(record)
            .map_err(|e| format!("cannot serialize execution record: {e}"))?;
        let mut file =
            File::create(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("cannot persist execution record: {e}"))?;
        fs::rename(&tmp, &path).map_err(|e| format!("cannot replace execution record: {e}"))?;
        if let Ok(dir) = File::open(path.parent().unwrap_or(&self.root)) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    fn append_event(&self, record: &ExecutionRecord, detail: &str) -> Result<(), String> {
        let path = self.root.join("journal.jsonl");
        let event = JournalEvent {
            timestamp_ms: now_ms(),
            execution_id: record.execution_id.clone(),
            status: record.status,
            detail: detail.to_owned(),
        };
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("cannot open runtime journal: {e}"))?;
        serde_json::to_writer(&mut file, &event)
            .map_err(|e| format!("cannot encode runtime journal event: {e}"))?;
        file.write_all(b"\n")
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("cannot persist runtime journal event: {e}"))
    }

    fn record_path(&self, id: &str) -> PathBuf {
        self.root.join("executions").join(format!("{id}.json"))
    }
}

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("invalid execution ID".to_owned());
    }
    Ok(())
}

fn is_legal_transition(from: ExecutionStatus, to: ExecutionStatus) -> bool {
    use ExecutionStatus::*;
    matches!(
        (from, to),
        (Created, Prepared | Failed | Cancelled)
            | (Prepared, Running | Failed | Cancelled)
            | (
                Running,
                AwaitingVerification | Interrupted | Failed | Cancelled
            )
            | (Interrupted, Running | Failed | Cancelled)
            | (
                AwaitingVerification,
                Verified | Rejected | Interrupted | Failed | Cancelled
            )
            | (
                Verified,
                Approved | Rejected | AwaitingVerification | Cancelled
            )
            | (
                AwaitingApproval,
                Approved | Rejected | AwaitingVerification | Cancelled
            )
            | (Approved, AwaitingVerification | Rejected | Cancelled)
            | (Failed, Cancelled)
            | (Rejected, Cancelled)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beads::WorkItem;

    fn test_root() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "manufaktur-state-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn record() -> ExecutionRecord {
        let now = now_ms();
        ExecutionRecord {
            execution_id: "exec-test-1".to_owned(),
            work_item: WorkItem {
                id: "bd-1".to_owned(),
                title: "task".to_owned(),
                description: "desc".to_owned(),
                status: "open".to_owned(),
                priority: Some(1),
                item_type: "task".to_owned(),
            },
            repo: PathBuf::from("/repo"),
            worktree: PathBuf::from("/worktree"),
            base_commit: None,
            status: ExecutionStatus::Created,
            authority_grant: vec!["write:worktree".to_owned(), "network:none".to_owned()],
            agent_program: "/bin/true".to_owned(),
            agent_args: vec![],
            agent_pid: None,
            artifact_digest: None,
            artifact_path: None,
            verification: None,
            approval: None,
            applied_commit: None,
            rejection: None,
            closure: None,
            created_at_ms: now,
            updated_at_ms: now,
        }
    }

    #[test]
    fn persists_records_and_journal_transitions() {
        let root = test_root();
        let store = ExecutionStore::new(&root);
        let mut record = record();
        store.create(&record).unwrap();
        store
            .transition(&mut record, ExecutionStatus::Prepared, "checkout prepared")
            .unwrap();
        assert_eq!(
            store.load("exec-test-1").unwrap().status,
            ExecutionStatus::Prepared
        );
        assert_eq!(
            fs::read_to_string(root.join("journal.jsonl"))
                .unwrap()
                .lines()
                .count(),
            2
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_illegal_transition() {
        let root = test_root();
        let store = ExecutionStore::new(&root);
        let mut record = record();
        store.create(&record).unwrap();
        assert!(
            store
                .transition(&mut record, ExecutionStatus::Approved, "bad")
                .is_err()
        );
        let _ = fs::remove_dir_all(root);
    }
}
