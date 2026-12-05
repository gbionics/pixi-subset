// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
mod cli;
mod pixi;
mod state;

use clap::{Args, Parser, Subcommand};
use miette::IntoDiagnostic;
use state::{Selection, State};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
};

fn normalize_python_name(name: &str) -> String {
    let mut result = String::new();
    for c in name.to_ascii_lowercase().chars() {
        if matches!(c, '-' | '_' | '.') {
            if !result.ends_with('-') {
                result.push('-');
            }
        } else {
            result.push(c);
        }
    }
    result
}

#[derive(Parser)]
struct Management {
    #[arg(long, short = 'm', global = true, conflicts_with = "workspace")]
    manifest_path: Option<OsString>,
    #[arg(long, short = 'w', global = true)]
    workspace: Option<OsString>,
    #[arg(long, short = 'e', global = true)]
    environment: Option<String>,
    #[arg(long, global = true)]
    config_file: Option<OsString>,
    #[arg(long, global = true)]
    no_config: bool,
    #[command(subcommand)]
    command: SelectionCommand,
}
#[derive(Subcommand)]
enum SelectionCommand {
    Include(Packages),
    Exclude(Packages),
    Reset,
    Show {
        #[arg(long)]
        json: bool,
    },
}
#[derive(Args)]
#[group(required = true, multiple = false)]
struct Packages {
    #[arg(num_args=1..)]
    packages: Vec<String>,
    #[arg(long)]
    all: bool,
}

fn main() -> miette::Result<()> {
    let Some(invocation) = cli::Invocation::parse(std::env::args_os().skip(1))? else {
        return Ok(());
    };
    if invocation.verb == "doctor" {
        return doctor(invocation);
    }
    if cli::MANAGEMENT.contains(&invocation.verb.as_str()) {
        return manage(invocation);
    }
    let native = pixi::help(&invocation.pixi, &invocation.verb)?;
    let materializes =
        ["install", "run", "shell", "shell-hook"].contains(&invocation.verb.as_str());
    let scan = native.scan(&invocation.args, invocation.verb == "run", materializes)?;
    if scan.has("help") || scan.has("h") || scan.has("script") {
        return pixi::run(pixi::child(
            &invocation.pixi,
            &invocation.verb,
            &invocation.args,
        ));
    }
    if scan.has("subset-file") {
        miette::bail!(
            "--subset-file is managed by the extension; change the selection with include/exclude/reset"
        );
    }
    let no_install = ["run", "shell", "shell-hook"].contains(&invocation.verb.as_str())
        && (scan.has("no-install")
            || env_flag("PIXI_NO_INSTALL")
            || scan.has("as-is")
            || (invocation.verb == "run" && (scan.has("dry-run") || scan.positionals.is_empty())));
    if no_install {
        if scan.prune {
            miette::bail!("--prune cannot be combined with a non-installing operation");
        }
        let mut forwarded = Vec::new();
        if !scan.has("as-is") && !scan.has("no-install") {
            forwarded.push("--no-install".into());
        }
        if !scan.has("frozen")
            && !scan.has("locked")
            && !env_flag("PIXI_FROZEN")
            && !env_flag("PIXI_LOCKED")
        {
            forwarded.push("--frozen".into());
        }
        forwarded.extend(scan.args);
        return pixi::run(pixi::child(&invocation.pixi, &invocation.verb, &forwarded));
    }
    pixi::require_capabilities(&invocation.verb, &native, scan.prune)?;
    let mut forwarded = Vec::new();
    if !scan.has("frozen")
        && !scan.has("locked")
        && !env_flag("PIXI_FROZEN")
        && !env_flag("PIXI_LOCKED")
    {
        forwarded.push("--frozen".into());
    }
    if invocation.verb == "list" {
        if !scan.has("installed") {
            forwarded.push("--installed".into());
        }
        if !scan.has("no-install") {
            forwarded.push("--no-install".into());
        }
        forwarded.extend(scan.args);
        return pixi::run(pixi::child(&invocation.pixi, &invocation.verb, &forwarded));
    }
    let mut discovery = scan.discovery();
    if let Some(platform) = scan
        .options
        .get("platform")
        .and_then(|values| values.last())
    {
        if !pixi::help(&invocation.pixi, "info")?.supports("platform") {
            miette::bail!(
                "native `pixi info --json` lacks --platform for target-specific dependency roots; see docs/pixi-cli-gaps.md"
            );
        }
        discovery.extend([OsString::from("--platform"), platform.clone()]);
    }
    let workspace = pixi::Workspace::discover(&invocation.pixi, &discovery)?;
    let directory = workspace.root()?.join(".pixi");
    fs::create_dir_all(&directory).into_diagnostic()?;
    let guard = state_lock(&directory)?;
    let state = State::load(&directory.join("subset.toml"))?;
    let defaults = State::load(&workspace.root()?.join("pixi-subset.toml"))?;
    let snapshot = workspace.snapshot(&state, &defaults);
    let mut file = tempfile::Builder::new()
        .prefix("subset-effective-")
        .suffix(".toml")
        .tempfile_in(&directory)
        .into_diagnostic()?;
    file.write_all(
        toml::to_string_pretty(&snapshot)
            .into_diagnostic()?
            .as_bytes(),
    )
    .into_diagnostic()?;
    // Close the handle before launching the child, including on Windows.
    let path = file.into_temp_path();
    drop(guard);
    forwarded.extend([
        OsString::from("--subset-file"),
        path.as_os_str().to_os_string(),
    ]);
    if materializes && (scan.prune || !scan.has("no-prune")) {
        forwarded.push(if scan.prune { "--prune" } else { "--no-prune" }.into());
    }
    if invocation.verb == "tree" && !scan.has("no-install") {
        forwarded.push("--no-install".into());
    }
    forwarded.extend(scan.args);
    let status = pixi::status(pixi::child(&invocation.pixi, &invocation.verb, &forwarded))?;
    drop(path);
    if !status.success() {
        pixi::exit_status(status);
    }
    Ok(())
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| matches!(value.as_str(), "1" | "true"))
}

fn state_lock(directory: &std::path::Path) -> miette::Result<std::fs::File> {
    let guard = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join("subset.lock"))
        .into_diagnostic()?;
    fs2::FileExt::lock_exclusive(&guard).into_diagnostic()?;
    Ok(guard)
}

fn manage(invocation: cli::Invocation) -> miette::Result<()> {
    let parsed = Management::parse_from(
        std::iter::once(OsString::from("pixi-subset"))
            .chain(std::iter::once(invocation.verb.into()))
            .chain(invocation.args),
    );
    let mut discovery = Vec::new();
    for (flag, value) in [
        ("--manifest-path", parsed.manifest_path),
        ("--workspace", parsed.workspace),
        ("--config-file", parsed.config_file),
    ] {
        if let Some(value) = value {
            discovery.extend([flag.into(), value]);
        }
    }
    if parsed.no_config {
        discovery.push("--no-config".into());
    }
    let workspace = pixi::Workspace::discover(&invocation.pixi, &discovery)?;
    let name = parsed
        .environment
        .or_else(|| std::env::var("PIXI_ENVIRONMENT_NAME").ok())
        .unwrap_or_else(|| "default".into());
    let declared = workspace.environment(&name)?.declared();
    let directory = workspace.root()?.join(".pixi");
    fs::create_dir_all(&directory).into_diagnostic()?;
    let _guard = state_lock(&directory)?;
    let path = directory.join("subset.toml");
    let mut state = State::load(&path)?;
    let defaults = State::load(&workspace.root()?.join("pixi-subset.toml"))?;
    let mut selected = state::canonical(
        &state.selection(&name, &defaults.selection(&name, &declared)),
        &declared,
    );
    match parsed.command {
        SelectionCommand::Show { json } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&selected).into_diagnostic()?
                );
            } else {
                for package in selected {
                    println!("{package}");
                }
            }
            return Ok(());
        }
        SelectionCommand::Reset => {
            state.environments.remove(&name);
        }
        SelectionCommand::Include(packages) => {
            if packages.all {
                selected = declared;
            } else {
                let requested = state::canonical(
                    &packages.packages.into_iter().collect::<Selection>(),
                    &declared,
                );
                state::validate(&requested, &declared)?;
                selected.extend(requested);
            }
            state
                .environments
                .insert(name, state::Environment { packages: selected });
        }
        SelectionCommand::Exclude(packages) => {
            if packages.all {
                selected.clear();
            } else {
                let requested = state::canonical(
                    &packages.packages.into_iter().collect::<Selection>(),
                    &declared,
                );
                selected.retain(|name| !requested.contains(name));
            }
            state
                .environments
                .insert(name, state::Environment { packages: selected });
        }
    }
    state.save(&path)
}

fn doctor(invocation: cli::Invocation) -> miette::Result<()> {
    let json = invocation.args == [OsString::from("--json")];
    if !json && !invocation.args.is_empty() {
        miette::bail!("usage: pixi subset [--pixi PATH] doctor [--json]");
    }
    let mut reports = Vec::new();
    for verb in cli::WRAPPED {
        let help = pixi::help(&invocation.pixi, verb)?;
        let required = if verb == "list" {
            vec!["installed"]
        } else if verb == "tree" {
            vec!["subset-file"]
        } else {
            vec!["subset-file", "no-prune", "prune"]
        };
        let missing: Vec<_> = required
            .into_iter()
            .filter(|name| !help.supports(name))
            .map(|name| format!("--{name}"))
            .collect();
        reports.push(serde_json::json!({"command": verb, "missing": missing}));
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&reports).into_diagnostic()?
        );
    } else {
        println!("Required upstream subset contract (proposed; not present in Pixi 0.86):");
        for row in &reports {
            let missing: Vec<_> = row["missing"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            println!(
                "{}: {}",
                row["command"].as_str().unwrap(),
                if missing.is_empty() {
                    "available".into()
                } else {
                    format!("missing {}", missing.join(", "))
                }
            );
        }
        println!(
            "Correct selection-aware revalidation is also required; help alone does not establish behavioral compatibility. See docs/pixi-cli-gaps.md."
        );
    }
    if reports
        .iter()
        .any(|row| !row["missing"].as_array().unwrap().is_empty())
    {
        miette::bail!("native subset capabilities are missing; see docs/pixi-cli-gaps.md");
    }
    Ok(())
}
