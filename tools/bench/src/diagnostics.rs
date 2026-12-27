#[cfg(target_os = "macos")]
use crate::platform;
use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about = "Desktop app end-to-end performance benchmarks")]
pub struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "Check macOS instrumentation and installed targets")]
    Doctor,
    #[command(about = "List active macOS displays and their zero-based indices")]
    Displays,
}

pub fn execute(cli: Cli) -> Result<()> {
    match cli.command {
        Commands::Doctor => doctor(),
        Commands::Displays => displays(),
    }
}

#[cfg(target_os = "macos")]
fn doctor() -> Result<()> {
    platform::macos::doctor(&platform::macos::Macos);
    Ok(())
}

#[cfg(target_os = "macos")]
fn displays() -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&platform::macos::active_displays()?)?);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn displays() -> Result<()> {
    anyhow::bail!("bench displays requires macOS")
}

#[cfg(not(target_os = "macos"))]
fn doctor() -> Result<()> {
    anyhow::bail!("bench doctor requires macOS")
}
