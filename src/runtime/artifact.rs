//! The candidate artifact: a patch against the commit the execution started
//! from, identified by its SHA-256.

use super::Runtime;
use crate::git;
use crate::state::ExecutionRecord;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::Command;

impl Runtime {
    pub(super) fn capture_artifact(&self, record: &mut ExecutionRecord) -> Result<String, String> {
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
        let git_dir = git::line(&record.repo, &["rev-parse", "--absolute-git-dir"])?;
        let index = out.with_extension("index");
        let _ = fs::remove_file(&index);
        let git = |args: &[&str]| {
            git::run(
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

    pub(super) fn checkout_digest(
        &self,
        record: &ExecutionRecord,
        checkout: &Path,
    ) -> Result<String, String> {
        self.write_patch(record, checkout, &checkout.with_extension("patch"))
    }

    /// Builds `checkout` from the base commit and the saved patch, and confirms
    /// that it reproduces the expected digest.
    pub(super) fn prepare_checkout(
        &self,
        record: &ExecutionRecord,
        checkout: &Path,
        digest: &str,
    ) -> Result<(), String> {
        git::remove_worktree(&record.repo, checkout);
        fs::create_dir_all(checkout.parent().unwrap()).map_err(|e| e.to_string())?;
        git::add_worktree(&record.repo, checkout, &base_commit(record)?)?;
        let patch = record
            .artifact_path
            .as_ref()
            .ok_or_else(|| "execution has no patch artifact".to_owned())?;
        if fs::metadata(patch).map_err(|e| e.to_string())?.len() > 0 {
            git::run(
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

pub(super) fn base_commit(record: &ExecutionRecord) -> Result<String, String> {
    record.base_commit.clone().ok_or_else(|| {
        "execution record has no base commit (written by an older version); start a new run"
            .to_owned()
    })
}

pub(super) fn sha256(path: &Path) -> Result<String, String> {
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
