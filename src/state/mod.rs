//! Execution records and where they are kept.

mod record;
mod store;

pub use record::*;
pub use store::ExecutionStore;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beads::WorkItem;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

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
        ExecutionRecord::new(
            "exec-test-1".to_owned(),
            WorkItem {
                id: "bd-1".to_owned(),
                title: "task".to_owned(),
                description: "desc".to_owned(),
                status: "open".to_owned(),
                priority: Some(1),
                item_type: "task".to_owned(),
            },
            PathBuf::from("/repo"),
            PathBuf::from("/worktree"),
            "0000000".to_owned(),
            "/bin/true".to_owned(),
            vec![],
        )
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
