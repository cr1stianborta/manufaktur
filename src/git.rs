//! Thin wrappers over the `git` command line.

use std::fs;
use std::path::Path;
use std::process::Command;

pub fn run(command: &mut Command) -> Result<Vec<u8>, String> {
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

pub fn line(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = run(Command::new("git").arg("-C").arg(repo).args(args))?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

pub fn head(repo: &Path) -> Result<String, String> {
    line(repo, &["rev-parse", "HEAD"])
}

/// Whether the checked-out branch contains `commit`.
pub fn is_on_branch(repo: &Path, commit: &str) -> bool {
    line(repo, &["merge-base", "--is-ancestor", commit, "HEAD"]).is_ok()
}

pub fn add_worktree(repo: &Path, worktree: &Path, commit: &str) -> Result<(), String> {
    run(Command::new("git")
        .arg("-C")
        .arg(repo)
        // --force: reuse a path whose earlier checkout was deleted.
        .args(["worktree", "add", "--force", "--detach"])
        .arg(worktree)
        .arg(commit))
    .map(|_| ())
    .map_err(|e| format!("git worktree add failed: {e}"))
}

pub fn remove_worktree(repo: &Path, checkout: &Path) {
    let removed = run(Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["worktree", "remove", "--force"])
        .arg(checkout));
    if removed.is_err() {
        let _ = fs::remove_dir_all(checkout);
    }
}
