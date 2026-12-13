//! Command-line arguments.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "manufaktur",
    version,
    about = "A Beads-integrated agent runtime prototype"
)]
pub struct Cli {
    #[arg(long, global = true, default_value_t = 1800)]
    pub timeout_seconds: u64,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Initialize persistent Beads and Manufaktur state.
    Init {
        #[command(flatten)]
        workspace: Workspace,
    },
    /// List Beads work items that are ready to claim.
    Ready {
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Create a task through Beads.
    Create {
        #[arg(long)]
        title: String,
        #[arg(long)]
        description: String,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Add a Beads dependency edge: child is blocked by parent.
    Depend {
        #[arg(long)]
        child: String,
        #[arg(long)]
        parent: String,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Run one ready Beads item with a configurable agent command.
    Run {
        #[arg(long)]
        work_item: String,
        #[command(flatten)]
        agent: Agent,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Run the first ready item returned by Beads using the configured agent.
    RunReady {
        #[command(flatten)]
        agent: Agent,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Resume an interrupted attempt from its durable record and existing checkout.
    Resume {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        assume_stopped: bool,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Run an independent verification command against the saved artifact version.
    Verify {
        #[arg(long)]
        execution: String,
        #[arg(long)]
        command: String,
        #[arg(long = "arg", action = clap::ArgAction::Append)]
        args: Vec<String>,
        #[command(flatten)]
        workspace: Workspace,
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
        #[command(flatten)]
        workspace: Workspace,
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
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Commit the approved patch and advance the checked-out branch to it.
    Apply {
        #[arg(long)]
        execution: String,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Cancel an execution and make its Beads item ready again.
    Release {
        #[arg(long)]
        execution: String,
        #[command(flatten)]
        workspace: Workspace,
    },
    /// Show a durable execution record.
    Status {
        #[arg(long)]
        execution: String,
        #[command(flatten)]
        workspace: Workspace,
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
        #[command(flatten)]
        workspace: Workspace,
    },
}

// Options every command takes. Not a doc comment: clap would show it in --help.
#[derive(Debug, Args)]
pub struct Workspace {
    #[arg(long)]
    pub repo: Option<PathBuf>,
    #[arg(long)]
    pub state_dir: Option<PathBuf>,
    #[arg(long, default_value = "bd")]
    pub bd: PathBuf,
}

#[derive(Debug, Args)]
pub struct Agent {
    #[arg(long)]
    pub agent_command: String,
    #[arg(long = "agent-arg", action = clap::ArgAction::Append)]
    pub agent_args: Vec<String>,
}

impl Command {
    pub fn workspace(&self) -> &Workspace {
        match self {
            Self::Init { workspace, .. }
            | Self::Ready { workspace, .. }
            | Self::Create { workspace, .. }
            | Self::Depend { workspace, .. }
            | Self::Run { workspace, .. }
            | Self::RunReady { workspace, .. }
            | Self::Resume { workspace, .. }
            | Self::Verify { workspace, .. }
            | Self::Approve { workspace, .. }
            | Self::Reject { workspace, .. }
            | Self::Apply { workspace, .. }
            | Self::Release { workspace, .. }
            | Self::Status { workspace, .. }
            | Self::Close { workspace, .. } => workspace,
        }
    }
}
