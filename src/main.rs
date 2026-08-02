//! lifecycle-forge — declarative lifecycle policies for cloud + Kubernetes
//! resources. See `README.md` for usage; `CLAUDE.md` for design.

mod audit;
mod eval;
mod policy;
mod resource;

use anyhow::Result;
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "lifecycle-forge",
    version,
    about = "Declarative lifecycle policy evaluator (TTL, storage transitions, expiry)",
    long_about = None,
)]
struct Cli {
    /// Increase logging verbosity (-v info, -vv debug, -vvv trace).
    #[arg(short, action = clap::ArgAction::Count)]
    verbose: u8,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Evaluate policies against resources; emit an action plan.
    Eval {
        #[arg(short, long)]
        policies: PathBuf,
        #[arg(short, long)]
        resources: PathBuf,
        /// Output format: human (default), json.
        #[arg(long, default_value = "human")]
        format: String,
        /// Exit zero even if actions are planned.
        #[arg(long)]
        no_fail: bool,
    },

    /// Report resources that match no policy.
    Audit {
        #[arg(short, long)]
        policies: PathBuf,
        #[arg(short, long)]
        resources: PathBuf,
        #[arg(long, default_value = "human")]
        format: String,
    },

    /// Inspect a single policy.
    Policy {
        #[command(subcommand)]
        action: PolicyAction,
    },
}

#[derive(Subcommand, Debug)]
enum PolicyAction {
    /// Print the named policy from a policies file.
    Print {
        #[arg(short, long)]
        policies: PathBuf,
        id: String,
    },
    /// List all policy IDs in a policies file.
    List {
        #[arg(short, long)]
        policies: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    init_tracing(cli.verbose);

    match cli.command {
        Command::Eval {
            policies,
            resources,
            format,
            no_fail,
        } => {
            let p = policy::load(&policies)?;
            let r = resource::load(&resources)?;
            let plan = eval::run(&p, &r, Utc::now())?;
            match format.as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&plan)?),
                _ => println!("{}", plan.render_human()),
            }
            if !plan.actions.is_empty() && !no_fail {
                std::process::exit(1);
            }
        }
        Command::Audit {
            policies,
            resources,
            format,
        } => {
            let p = policy::load(&policies)?;
            let r = resource::load(&resources)?;
            let report = audit::run(&p, &r)?;
            match format.as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&report)?),
                _ => println!("{}", report.render_human()),
            }
            // Non-zero exit if coverage drops below 95%.
            if report.coverage_pct < 95.0 {
                std::process::exit(1);
            }
        }
        Command::Policy { action } => match action {
            PolicyAction::List { policies } => {
                let p = policy::load(&policies)?;
                for pol in &p.policies {
                    let desc = pol
                        .description
                        .as_deref()
                        .unwrap_or("(no description)");
                    println!("{:32}  {}", pol.id, desc);
                }
            }
            PolicyAction::Print { policies, id } => {
                let p = policy::load(&policies)?;
                let pol = p
                    .policies
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| anyhow::anyhow!("policy `{id}` not found"))?;
                println!("{}", serde_yaml::to_string(pol)?);
            }
        },
    }
    Ok(())
}

fn init_tracing(verbosity: u8) {
    let level = match verbosity {
        0 => "warn",
        1 => "info",
        2 => "debug",
        _ => "trace",
    };
    let filter = std::env::var("RUST_LOG").unwrap_or_else(|_| format!("lifecycle_forge={level}"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}
