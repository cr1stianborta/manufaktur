use std::fs::{self, File};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Runs outside the sandbox, where the sandboxed program cannot signal it.
/// It is told when the operator process dies and then kills the sandbox.
const SUPERVISOR_SCRIPT: &str = r#"
operator="$1"; shift
job= stopped=
stop() { stopped=1; [ -z "$job" ] || kill -KILL "$job" 2>/dev/null; }
trap stop HUP INT QUIT TERM
# The operator may have died before the death signal was armed.
[ "$PPID" = "$operator" ] || exit 1
"$@" </dev/null &
job=$!
[ -z "$stopped" ] || kill -KILL "$job" 2>/dev/null
while :; do
  wait "$job"; status=$?
  kill -0 "$job" 2>/dev/null || exit "$status"
done
"#;

const SANDBOX_SCRIPT: &str = r#"
set -eu
time_limit="$1"
shift
program="$1"
shift
mount --make-rprivate /
mount -t tmpfs -o size=1g tmpfs /tmp
mkdir -p /tmp/manufaktur /tmp/manufaktur/workspace
mount --bind /proc/self/cwd /tmp/manufaktur/workspace
mount -t tmpfs tmpfs /home
mount -t tmpfs tmpfs /root
mount -t tmpfs tmpfs /run
mkdir -p /home/agent

# A private /dev: the host's block devices must not be reachable.
mkdir /tmp/dev
# Mode 755: in a sticky directory, `> /dev/null` fails for a non-root operator.
mount -t tmpfs -o mode=755 tmpfs /tmp/dev
for node in null zero full random urandom tty; do
  : > "/tmp/dev/$node"
  mount --bind "/dev/$node" "/tmp/dev/$node"
done
mkdir /tmp/dev/shm
ln -s /proc/self/fd /tmp/dev/fd
ln -s /proc/self/fd/0 /tmp/dev/stdin
ln -s /proc/self/fd/1 /tmp/dev/stdout
ln -s /proc/self/fd/2 /tmp/dev/stderr
mount --rbind /tmp/dev /dev
umount -R /tmp/dev

# Everything else is read-only, apart from the private tmpfs mounts and the
# workspace.
for path in /proc/sys /proc/sysrq-trigger; do
  [ ! -e "$path" ] || mount --bind "$path" "$path"
done
for escaped in $(awk '{print $5}' /proc/self/mountinfo); do
  point=$(printf "$(printf '%s' "$escaped" | sed 's/%/%%/g')")
  case "$point" in
    /dev/*|/proc|/tmp|/tmp/*|/home|/home/*|/root|/root/*|/run|/run/*) continue ;;
  esac
  mount -o remount,bind,ro "$point"
done
mount -t tmpfs tmpfs /dev/shm

cd /tmp/manufaktur/workspace
export HOME=/home/agent
export TMPDIR=/tmp
export PATH=/usr/local/bin:/usr/bin:/bin
# Whoever built these mounts can also undo them. A nested user namespace locks
# them, so the program cannot make anything writable or uncover hidden paths.
# `timeout` stays PID 1: the program cannot stop or kill it, and it must not
# change user namespace itself, which would clear the signal that ends the
# sandbox together with its parent. The supervisor starts us in the background,
# so SIGINT and SIGQUIT are restored for the program.
exec timeout --signal=TERM --kill-after=5s "${time_limit}s" \
  unshare --user --map-root-user --mount --net -- \
  env --default-signal=INT,QUIT "$program" "$@"
"#;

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
    pub fn execute(
        &self,
        workspace: &Path,
        program: &str,
        args: &[String],
        task_id: &str,
        execution_id: &str,
        prompt: &str,
        stdout_path: &Path,
        stderr_path: &Path,
    ) -> Result<SandboxOutcome, String> {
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
        let outcome = runner.execute(
            &workspace,
            "/bin/sh",
            &["-c".into(), "test -z \"$(find /home -mindepth 1 -maxdepth 1 -type f -print -quit)\" && test \"$HOME\" = /home/agent && test -r /etc/hostname && echo fake-ok".into()],
            "bd-test",
            "exec-test",
            "fake prompt",
            &stdout,
            &stderr,
        ).unwrap();
        assert!(
            outcome.success(),
            "stderr: {}",
            fs::read_to_string(&stderr).unwrap_or_default()
        );
        assert!(fs::read_to_string(stdout).unwrap().contains("fake-ok"));
        let _ = fs::remove_dir_all(root);
    }
}
