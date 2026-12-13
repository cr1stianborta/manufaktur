//! What is recorded about an execution, and how its status may change.

use crate::beads::WorkItem;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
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

impl ExecutionRecord {
    /// A record in `Created`, before its checkout exists.
    pub fn new(
        execution_id: String,
        work_item: WorkItem,
        repo: PathBuf,
        worktree: PathBuf,
        base_commit: String,
        agent_program: String,
        agent_args: Vec<String>,
    ) -> Self {
        let now = now_ms();
        Self {
            execution_id,
            work_item,
            repo,
            worktree,
            base_commit: Some(base_commit),
            status: ExecutionStatus::Created,
            authority_grant: [
                "read:task-description",
                "write:task-worktree",
                "network:none",
                "host-environment:none",
            ]
            .map(str::to_owned)
            .to_vec(),
            agent_program,
            agent_args,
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
}

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub(super) fn is_legal_transition(from: ExecutionStatus, to: ExecutionStatus) -> bool {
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
