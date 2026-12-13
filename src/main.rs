mod beads;
mod runtime;
mod sandbox;
mod state;

use clap::{Parser, Subcommand};
use runtime::Runtime;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "manufaktur",
    version,
    about = "A Beads-integrated agent runtime prototype"
)]
struct Cli {
    #[arg(long, global = true, default_value_t = 1800)]
    timeout_seconds: u64,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Initialize persistent Beads and Manufaktur state.
    Init {
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// List Beads work items that are ready to claim.
    Ready {
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Create a task through Beads.
    Create {
        #[arg(long)]
        title: String,
        #[arg(long)]
        description: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Add a Beads dependency edge: child is blocked by parent.
    Depend {
        #[arg(long)]
        child: String,
        #[arg(long)]
        parent: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Run one ready Beads item with a configurable agent command.
    Run {
        #[arg(long)]
        work_item: String,
        #[arg(long)]
        agent_command: String,
        #[arg(long = "agent-arg", action = clap::ArgAction::Append)]
        agent_args: Vec<String>,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Run the first ready item returned by Beads using the configured agent.
    RunReady {
        #[arg(long)]
        agent_command: String,
        #[arg(long = "agent-arg", action = clap::ArgAction::Append)]
        agent_args: Vec<String>,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Resume an interrupted attempt from its durable record and existing checkout.
    Resume {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        assume_stopped: bool,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Run an independent verification command against the saved artifact version.
    Verify {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        command: String,
        #[arg(long = "arg", action = clap::ArgAction::Append)]
        args: Vec<String>,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Approve the exact artifact version that passed verification.
    Approve {
        #[arg(long)]
        execution: String,
        /// Name of whoever approves. Recorded as declared, not authenticated.
        #[arg(long)]
        reviewer: String,
        #[arg(long, default_value = "repository-change")]
        scope: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Refuse a candidate so it can never be approved or applied.
    Reject {
        #[arg(long)]
        execution: String,
        /// Name of whoever rejects. Recorded as declared, not authenticated.
        #[arg(long)]
        reviewer: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Commit the approved patch and advance the checked-out branch to it.
    Apply {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Cancel an execution and make its Beads item ready again.
    Release {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Show a durable execution record.
    Status {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
    /// Explicitly close the associated Beads item after approval.
    Close {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        reason: String,
        /// Close although the change is not on the branch. Dependent items are released.
        #[arg(long)]
        without_apply: bool,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[arg(long, default_value = "bd")]
        bd: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    let (repo_arg, state_arg, bd, action) = match cli.command {
        Commands::Init {
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Init),
        Commands::Ready {
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Ready),
        Commands::Create {
            title,
            description,
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Create { title, description }),
        Commands::Depend {
            child,
            parent,
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Depend { child, parent }),
        Commands::Run {
            work_item,
            agent_command,
            agent_args,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::Run {
                work_item,
                agent_command,
                agent_args,
            },
        ),
        Commands::RunReady {
            agent_command,
            agent_args,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::RunReady {
                agent_command,
                agent_args,
            },
        ),
        Commands::Resume {
            execution,
            assume_stopped,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::Resume {
                execution,
                assume_stopped,
            },
        ),
        Commands::Verify {
            execution,
            command,
            args,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::Verify {
                execution,
                command,
                args,
            },
        ),
        Commands::Apply {
            execution,
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Apply { execution }),
        Commands::Approve {
            execution,
            reviewer,
            scope,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::Approve {
                execution,
                reviewer,
                scope,
            },
        ),
        Commands::Reject {
            execution,
            reviewer,
            reason,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::Reject {
                execution,
                reviewer,
                reason,
            },
        ),
        Commands::Release {
            execution,
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Release { execution }),
        Commands::Status {
            execution,
            repo,
            state_dir,
            bd,
        } => (repo, state_dir, bd, Action::Status { execution }),
        Commands::Close {
            execution,
            reason,
            without_apply,
            repo,
            state_dir,
            bd,
        } => (
            repo,
            state_dir,
            bd,
            Action::Close {
                execution,
                reason,
                without_apply,
            },
        ),
    };
    let repo =
        absolute_path(repo_arg.unwrap_or(std::env::current_dir().map_err(|e| e.to_string())?))?;
    let state_dir = absolute_path(state_arg.unwrap_or_else(default_state_dir))?;
    let runtime = Runtime::new(state_dir.clone(), repo, bd, cli.timeout_seconds);
    match action {
        Action::Init => {
            let version = runtime.init()?;
            println!(
                "Initialized Beads {version} and Manufaktur state at {}",
                state_dir.display()
            );
        }
        Action::Ready => {
            let items = runtime.ready()?;
            if items.is_empty() {
                println!("No ready Beads work items.");
            } else {
                println!("ID\tPRI\tSTATUS\tTITLE");
                for item in items {
                    println!(
                        "{}\t{}\t{}\t{}",
                        item.id,
                        item.priority
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "-".to_owned()),
                        item.status,
                        item.title
                    );
                }
            }
        }
        Action::Create { title, description } => {
            let id = runtime.create_task(&title, &description)?;
            println!("Created Beads work item {id}");
        }
        Action::Depend { child, parent } => {
            runtime.add_dependency(&child, &parent)?;
            println!("Added dependency: {child} is blocked by {parent}");
        }
        Action::Run {
            work_item,
            agent_command,
            agent_args,
        } => {
            let record = runtime.run(&work_item, &agent_command, agent_args)?;
            print_record(&record)?;
        }
        Action::RunReady {
            agent_command,
            agent_args,
        } => {
            let record = runtime.run_ready(&agent_command, agent_args)?;
            print_record(&record)?;
        }
        Action::Resume {
            execution,
            assume_stopped,
        } => {
            let record = runtime.resume(&execution, assume_stopped)?;
            print_record(&record)?;
        }
        Action::Verify {
            execution,
            command,
            args,
        } => {
            let record = runtime.verify(&execution, &command, &args)?;
            print_record(&record)?;
        }
        Action::Apply { execution } => {
            let record = runtime.apply(&execution)?;
            print_record(&record)?;
        }
        Action::Approve {
            execution,
            reviewer,
            scope,
        } => {
            let record = runtime.approve(&execution, &reviewer, &scope)?;
            print_record(&record)?;
        }
        Action::Reject {
            execution,
            reviewer,
            reason,
        } => {
            let record = runtime.reject(&execution, &reviewer, &reason)?;
            print_record(&record)?;
        }
        Action::Release { execution } => {
            let record = runtime.release(&execution)?;
            print_record(&record)?;
        }
        Action::Status { execution } => {
            let record = runtime.status(&execution)?;
            print_record(&record)?;
        }
        Action::Close {
            execution,
            reason,
            without_apply,
        } => {
            runtime.close_work_item(&execution, &reason, without_apply)?;
            println!("Closed the associated Beads item for execution {execution}.");
        }
    }
    Ok(())
}

fn print_record(record: &state::ExecutionRecord) -> Result<(), String> {
    let json = serde_json::to_string_pretty(record)
        .map_err(|e| format!("cannot format execution record: {e}"))?;
    println!("{json}");
    Ok(())
}

fn default_state_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(".local/state/manufaktur")
    } else {
        PathBuf::from(".manufaktur-state")
    }
}

fn absolute_path(path: PathBuf) -> Result<PathBuf, String> {
    let path = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    if path.exists() {
        std::fs::canonicalize(&path).map_err(|e| format!("cannot resolve {}: {e}", path.display()))
    } else {
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        std::fs::canonicalize(&path).map_err(|e| format!("cannot resolve {}: {e}", path.display()))
    }
}

enum Action {
    Init,
    Ready,
    Create {
        title: String,
        description: String,
    },
    Depend {
        child: String,
        parent: String,
    },
    Run {
        work_item: String,
        agent_command: String,
        agent_args: Vec<String>,
    },
    RunReady {
        agent_command: String,
        agent_args: Vec<String>,
    },
    Resume {
        execution: String,
        assume_stopped: bool,
    },
    Verify {
        execution: String,
        command: String,
        args: Vec<String>,
    },
    Apply {
        execution: String,
    },
    Approve {
        execution: String,
        reviewer: String,
        scope: String,
    },
    Release {
        execution: String,
    },
    Status {
        execution: String,
    },
    Reject {
        execution: String,
        reviewer: String,
        reason: String,
    },
    Close {
        execution: String,
        reason: String,
        without_apply: bool,
    },
}
