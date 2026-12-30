mod checks;
mod mobile;
mod release;
mod scope;
mod version;

use anyhow::{Context, Result, bail, ensure};
use std::{env, process::Command};

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("Could not start {:?}", command.get_program()))?;
    ensure!(status.success(), "{:?} failed ({status})", command.get_program());
    Ok(())
}

fn output(command: &mut Command) -> Result<Vec<u8>> {
    let result = command
        .output()
        .with_context(|| format!("Could not start {:?}", command.get_program()))?;
    ensure!(
        result.status.success(),
        "{:?} failed ({})",
        command.get_program(),
        result.status
    );
    Ok(result.stdout)
}

fn run_build_number(args: &[&str]) -> Result<()> {
    let Some((&platform, rest)) = args.split_first() else {
        bail!(
            "Usage: scripts/ci build-number <desktop|android|ios|tvos> [--published N]... [--attempt N] [--override N]"
        );
    };
    let platform = version::Platform::parse(platform)?;
    let mut published = Vec::new();
    let mut attempt = 1u64;
    let mut override_num = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--published" => {
                i += 1;
                let value = *rest.get(i).context("Missing --published value")?;
                if !value.is_empty() {
                    published.push(value.parse()?);
                }
            }
            "--attempt" => {
                i += 1;
                attempt = rest.get(i).context("Missing --attempt value")?.parse()?;
            }
            "--override" => {
                i += 1;
                let value = *rest.get(i).context("Missing --override value")?;
                if !value.is_empty() {
                    override_num = Some(value.parse()?);
                }
            }
            other => bail!("Unknown build-number argument: {other}"),
        }
        i += 1;
    }
    println!("{}", version::build_number(platform, &published, attempt, override_num)?);
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["scope"] => scope::print(),
        ["version"] => version::print(),
        ["version", "check"] => version::check(false),
        ["version", "check", "--strict"] => version::check(true),
        ["version", "sync"] => version::sync(None),
        ["version", "sync", target] => version::sync(Some(target)),
        ["preview-version", version] => version::preview(version),
        ["build-number", rest @ ..] => run_build_number(rest),
        ["preview-plan", rest @ ..] => release::run_preview_plan(rest),
        ["manifest", rest @ ..] => release::run_manifest(rest),
        ["release-notes", rest @ ..] => release::run_release_notes(rest),
        ["stale-previews", rest @ ..] => release::run_stale_previews(rest),
        ["pre-push"] => checks::pre_push(),
        [group @ ("desktop" | "mobile" | "bench"), mode @ ("fmt" | "clippy")] => {
            checks::check(group, mode, None)
        }
        ["mobile", args @ ..] => mobile::run(args),
        _ => bail!(
            "Usage: scripts/ci scope | version [check [--strict] | sync [VERSION]] | preview-version VERSION | build-number PLATFORM ... | preview-plan ... | manifest ... | release-notes ... | stale-previews ... | {{desktop|mobile|bench}} {{fmt|clippy}} | pre-push"
        ),
    }
}
