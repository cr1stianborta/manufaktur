//! Durable storage: one JSON file per execution, an append-only journal and
//! the locks that serialise operators.

use super::record::{ExecutionRecord, ExecutionStatus, JournalEvent, is_legal_transition, now_ms};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("invalid execution ID".to_owned());
    }
    Ok(())
}
