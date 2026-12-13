use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const TESTED_BEADS_VERSION: &str = "1.4.0";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkItem {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default, alias = "issue_type")]
    pub item_type: String,
}

pub struct BeadsClient {
    program: PathBuf,
    beads_dir: PathBuf,
    repo_dir: PathBuf,
}

impl BeadsClient {
    pub fn new(program: impl Into<PathBuf>, state_dir: &Path, repo_dir: &Path) -> Self {
        Self {
            program: program.into(),
            beads_dir: state_dir.join(".beads"),
            repo_dir: repo_dir.to_path_buf(),
        }
    }

    pub fn version(&self) -> Result<String, String> {
        let output = Command::new(&self.program)
            .arg("--version")
            .output()
            .map_err(|e| format!("cannot launch bd at {}: {e}", self.program.display()))?;
        let text = output_text(&output)?;
        let version = text.split_whitespace().nth(2).unwrap_or("").trim();
        if !text.contains(&format!("bd version {TESTED_BEADS_VERSION}")) {
            return Err(format!(
                "unsupported Beads CLI version; this prototype is tested against bd {TESTED_BEADS_VERSION}, got: {}",
                text.trim()
            ));
        }
        Ok(if version.is_empty() {
            text.trim().to_owned()
        } else {
            version.to_owned()
        })
    }

    pub fn init(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.beads_dir).map_err(|e| e.to_string())?;
        self.run([
            OsStr::new("init"),
            OsStr::new("--quiet"),
            OsStr::new("--stealth"),
            OsStr::new("--skip-agents"),
            OsStr::new("--non-interactive"),
        ])?;
        Ok(())
    }

    pub fn ready(&self) -> Result<Vec<WorkItem>, String> {
        let output = self.run([OsStr::new("ready"), OsStr::new("--json")])?;
        serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("could not parse `bd ready --json`: {e}"))
    }

    pub fn show(&self, id: &str) -> Result<WorkItem, String> {
        let output = self.run([OsStr::new("show"), OsStr::new(id), OsStr::new("--json")])?;
        let value: Value = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("could not parse `bd show --json`: {e}"))?;
        let item_value = extract_item(&value)
            .ok_or_else(|| format!("`bd show {id} --json` returned no work item"))?;
        serde_json::from_value(item_value.clone())
            .map_err(|e| format!("could not decode Beads work item: {e}"))
    }

    pub fn claim(&self, id: &str) -> Result<(), String> {
        self.run([OsStr::new("update"), OsStr::new(id), OsStr::new("--claim")])?;
        Ok(())
    }

    /// Gives up a claim: the item becomes open and unassigned.
    pub fn reopen(&self, id: &str) -> Result<(), String> {
        self.run([
            OsStr::new("update"),
            OsStr::new(id),
            OsStr::new("--status"),
            OsStr::new("open"),
            OsStr::new("--assignee"),
            OsStr::new(""),
        ])?;
        Ok(())
    }

    pub fn create(&self, title: &str, description: &str) -> Result<String, String> {
        self.version()?;
        let output = Command::new(&self.program)
            .arg("create")
            .arg(title)
            .arg("--description")
            .arg(description)
            .args(["--type", "task", "--priority", "2", "--silent"])
            .env("BEADS_DIR", &self.beads_dir)
            .current_dir(&self.repo_dir)
            .output()
            .map_err(|e| format!("cannot launch bd: {e}"))?;
        let text = output_text(&output)?;
        let id = text.trim();
        if id.is_empty() {
            return Err("bd create returned an empty work-item ID".to_owned());
        }
        Ok(id.to_owned())
    }

    pub fn add_dependency(&self, child_id: &str, parent_id: &str) -> Result<(), String> {
        self.run([
            OsStr::new("dep"),
            OsStr::new("add"),
            OsStr::new(child_id),
            OsStr::new(parent_id),
        ])?;
        Ok(())
    }

    pub fn close(&self, id: &str, reason: &str) -> Result<(), String> {
        self.run([
            OsStr::new("close"),
            OsStr::new(id),
            OsStr::new("--reason"),
            OsStr::new(reason),
        ])?;
        Ok(())
    }

    fn run<I, S>(&self, args: I) -> Result<Output, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.version()?;
        let output = Command::new(&self.program)
            .args(args)
            .env("BEADS_DIR", &self.beads_dir)
            .current_dir(&self.repo_dir)
            .output()
            .map_err(|e| format!("cannot launch bd at {}: {e}", self.program.display()))?;
        output_text(&output)?;
        Ok(output)
    }
}

fn output_text(output: &Output) -> Result<String, String> {
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(format!(
            "bd exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn extract_item(value: &Value) -> Option<&Value> {
    match value {
        Value::Array(items) => items.first().and_then(extract_item),
        Value::Object(map) if map.contains_key("id") => Some(value),
        Value::Object(map) => map
            .get("issue")
            .or_else(|| map.get("item"))
            .and_then(extract_item),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_current_ready_work_fields() {
        let json = r#"{"id":"bd-1","title":"A task","description":"Do it","status":"open","priority":1,"issue_type":"task"}"#;
        let item: WorkItem = serde_json::from_str(json).unwrap();
        assert_eq!(item.id, "bd-1");
        assert_eq!(item.item_type, "task");
        assert_eq!(item.priority, Some(1));
    }

    #[test]
    fn extracts_item_from_array_and_envelope() {
        let value: Value = serde_json::from_str(r#"{"issue":{"id":"bd-2"}}"#).unwrap();
        assert_eq!(extract_item(&value).unwrap()["id"], "bd-2");

        let value: Value = serde_json::from_str(r#"[{"id":"bd-3"}]"#).unwrap();
        assert_eq!(extract_item(&value).unwrap()["id"], "bd-3");
    }
}
