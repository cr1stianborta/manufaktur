mod beads;
mod cli;
mod git;
mod runtime;
mod sandbox;
mod state;

use clap::Parser;
use cli::{Cli, Command};
use runtime::Runtime;
use state::ExecutionRecord;
use std::path::PathBuf;
use std::process::ExitCode;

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
    let workspace = cli.command.workspace();
    let repo = match &workspace.repo {
        Some(path) => absolute_path(path.clone())?,
        None => absolute_path(std::env::current_dir().map_err(|e| e.to_string())?)?,
    };
    let state_dir = absolute_path(
        workspace
            .state_dir
            .clone()
            .unwrap_or_else(default_state_dir),
    )?;
    let runtime = Runtime::new(
        state_dir.clone(),
        repo,
        workspace.bd.clone(),
        cli.timeout_seconds,
    );
    match cli.command {
        Command::Init { .. } => {
            let version = runtime.init()?;
            println!(
                "Initialized Beads {version} and Manufaktur state at {}",
                state_dir.display()
            );
        }
        Command::Ready { .. } => print_ready(&runtime)?,
        Command::Create {
            title, description, ..
        } => {
            let id = runtime.create_task(&title, &description)?;
            println!("Created Beads work item {id}");
        }
        Command::Depend { child, parent, .. } => {
            runtime.add_dependency(&child, &parent)?;
            println!("Added dependency: {child} is blocked by {parent}");
        }
        Command::Run {
            work_item, agent, ..
        } => print_record(&runtime.run(&work_item, &agent.agent_command, agent.agent_args)?)?,
        Command::RunReady { agent, .. } => {
            print_record(&runtime.run_ready(&agent.agent_command, agent.agent_args)?)?
        }
        Command::Resume {
            execution,
            assume_stopped,
            ..
        } => print_record(&runtime.resume(&execution, assume_stopped)?)?,
        Command::Verify {
            execution,
            command,
            args,
            ..
        } => print_record(&runtime.verify(&execution, &command, &args)?)?,
        Command::Approve {
            execution,
            reviewer,
            scope,
            ..
        } => print_record(&runtime.approve(&execution, &reviewer, &scope)?)?,
        Command::Reject {
            execution,
            reviewer,
            reason,
            ..
        } => print_record(&runtime.reject(&execution, &reviewer, &reason)?)?,
        Command::Apply { execution, .. } => print_record(&runtime.apply(&execution)?)?,
        Command::Release { execution, .. } => print_record(&runtime.release(&execution)?)?,
        Command::Status { execution, .. } => print_record(&runtime.status(&execution)?)?,
        Command::Close {
            execution,
            reason,
            without_apply,
            ..
        } => {
            runtime.close_work_item(&execution, &reason, without_apply)?;
            println!("Closed the associated Beads item for execution {execution}.");
        }
    }
    Ok(())
}

fn print_ready(runtime: &Runtime) -> Result<(), String> {
    let items = runtime.ready()?;
    if items.is_empty() {
        println!("No ready Beads work items.");
        return Ok(());
    }
    println!("ID\tPRI\tSTATUS\tTITLE");
    for item in items {
        let priority = item
            .priority
            .map_or_else(|| "-".to_owned(), |p| p.to_string());
        println!("{}\t{priority}\t{}\t{}", item.id, item.status, item.title);
    }
    Ok(())
}

fn print_record(record: &ExecutionRecord) -> Result<(), String> {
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
    if !path.exists() {
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    }
    std::fs::canonicalize(&path).map_err(|e| format!("cannot resolve {}: {e}", path.display()))
}
