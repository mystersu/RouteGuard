mod config;
mod daemon;
mod install;
mod route;

use std::path::PathBuf;
use std::process;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::config::AppConfig;
use crate::daemon::{command_check, command_run};
use crate::install::{
    command_install, command_reload, command_uninstall, InstallOptions, UninstallOptions,
};

#[derive(Debug, Parser)]
#[command(name = "routeguard")]
#[command(version, about = "macOS route drift guard for Tailscale + bridge interfaces")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    Run {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    Check {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    Reload {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    Install {
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        install_dir: Option<PathBuf>,
        #[arg(long)]
        subnet: Option<String>,
        #[arg(long = "target-interface")]
        target_interface: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    Uninstall {
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        purge_config: bool,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    PrintExampleConfig,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Run { config } => command_run(config),
        Commands::Check { config } => command_check(config),
        Commands::Reload { config } => command_reload(config),
        Commands::Install {
            config,
            install_dir,
            subnet,
            target_interface,
            yes,
        } => command_install(InstallOptions {
            config_path: config,
            install_dir,
            subnet,
            target_interface,
            yes,
        }),
        Commands::Uninstall {
            config,
            purge_config,
            yes,
        } => command_uninstall(UninstallOptions {
            config_path: config,
            purge_config,
            yes,
        }),
        Commands::PrintExampleConfig => {
            print!("{}", AppConfig::example_toml()?);
            Ok(())
        }
    }
}
