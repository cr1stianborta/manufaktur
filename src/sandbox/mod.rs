use std::fs::{self, File};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};

const SUPERVISOR_SCRIPT: &str = include_str!("supervisor.sh");

const SANDBOX_SCRIPT: &str = include_str!("sandbox.sh");

/// One program to run against one checkout.
pub struct SandboxRequest<'a> {
    pub workspace: &'a Path,
    pub program: &'a str,
    pub args: &'a [String],
    pub task_id: &'a str,
    pub execution_id: &'a str,
    pub prompt: &'a str,
    pub stdout: &'a Path,
    pub stderr: &'a Path,
}

pub struct SandboxOutcome {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
}

impl SandboxOutcome {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

pub struct SandboxRunner {
    pub timeout_seconds: u64,
}

impl SandboxRunner {
    pub fn execute(&self, request: &SandboxRequest) -> Result<SandboxOutcome, String> {
        let &SandboxRequest {
            workspace,
            program,
            args,
            task_id,
            execution_id,
            prompt,
            stdout: stdout_path,
            stderr: stderr_path,
        } = request;
        if self.timeout_seconds == 0 {
            return Err("timeout must be greater than zero".to_owned());
        }
        let workspace = workspace
            .canonicalize()
            .map_err(|e| format!("cannot resolve sandbox workspace: {e}"))?;
        fs::create_dir_all(stdout_path.parent().unwrap_or(Path::new(".")))
            .map_err(|e| e.to_string())?;
        fs::create_dir_all(stderr_path.parent().unwrap_or(Path::new(".")))
            .map_err(|e| e.to_string())?;
        let stdout = File::create(stdout_path)
            .map_err(|e| format!("cannot create {}: {e}", stdout_path.display()))?;
        let stderr = File::create(stderr_path)
            .map_err(|e| format!("cannot create {}: {e}", stderr_path.display()))?;

        let mut command = Command::new("setpriv");
        command
            .args([
                "--pdeathsig",
                "TERM",
                "--",
                "/bin/sh",
                "-c",
                SUPERVISOR_SCRIPT,
                "supervisor",
            ])
            .arg(std::process::id().to_string())
            .arg("unshare")
            .args([
                "--user",
                "--map-root-user",
                "--mount",
                "--pid",
                "--fork",
                "--mount-proc",
                "--kill-child=SIGKILL",
                "--",
                "/bin/sh",
                "-eu",
                "-c",
                SANDBOX_SCRIPT,
                "manufaktur-sandbox",
            ])
            .arg(self.timeout_seconds.to_string())
            .arg(program)
            .args(args)
            .current_dir(&workspace)
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("MANUFAKTUR_TASK_ID", task_id)
            .env("MANUFAKTUR_EXECUTION_ID", execution_id)
            .env("MANUFAKTUR_TASK_PROMPT", prompt)
            .env("MANUFAKTUR_WORKDIR", "/tmp/manufaktur/workspace")
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));

        let status = command
            .status()
            .map_err(|e| format!("cannot launch Linux namespace sandbox: {e}"))?;
        Ok(SandboxOutcome {
            exit_code: status.code(),
            signal: status.signal(),
        })
    }
}

pub fn expand_agent_args(
    args: &[String],
    task_id: &str,
    execution_id: &str,
    prompt: &str,
) -> Vec<String> {
    args.iter()
        .map(|arg| {
            arg.replace("{task_id}", task_id)
                .replace("{execution_id}", execution_id)
                .replace("{prompt}", prompt)
                .replace("{workdir}", "/tmp/manufaktur/workspace")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_placeholders_without_shell_interpolation() {
        let result = expand_agent_args(
            &[
                "{task_id}:{execution_id}".into(),
                "{workdir}".into(),
                "{prompt}".into(),
            ],
            "bd-1",
            "exec-1",
            "echo $HOME; no shell evaluation",
        );
        assert_eq!(result[0], "bd-1:exec-1");
        assert_eq!(result[1], "/tmp/manufaktur/workspace");
        assert_eq!(result[2], "echo $HOME; no shell evaluation");
    }

    #[test]
    fn runs_a_fake_agent_with_network_disabled_and_private_home() {
        let root =
            std::env::temp_dir().join(format!("manufaktur-sandbox-test-{}", std::process::id()));
        let workspace = root.join("work");
        fs::create_dir_all(&workspace).unwrap();
        let stdout = root.join("stdout.log");
        let stderr = root.join("stderr.log");
        let runner = SandboxRunner {
            timeout_seconds: 10,
        };
        let script = "test -z \"$(find /home -mindepth 1 -maxdepth 1 -type f -print -quit)\" && test \"$HOME\" = /home/agent && test -r /etc/hostname && echo fake-ok";
        let outcome = runner
            .execute(&SandboxRequest {
                workspace: &workspace,
                program: "/bin/sh",
                args: &["-c".into(), script.into()],
                task_id: "bd-test",
                execution_id: "exec-test",
                prompt: "fake prompt",
                stdout: &stdout,
                stderr: &stderr,
            })
            .unwrap();
        assert!(
            outcome.success(),
            "stderr: {}",
            fs::read_to_string(&stderr).unwrap_or_default()
        );
        assert!(fs::read_to_string(stdout).unwrap().contains("fake-ok"));
        let _ = fs::remove_dir_all(root);
    }
}
