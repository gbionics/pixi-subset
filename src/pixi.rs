// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
//! The installed executable is the sole authority for workspace discovery,
//! dependency interpretation, installation, activation and command execution.
use crate::{
    cli,
    state::{Environment, Selection, State},
};
use miette::{Context, IntoDiagnostic};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

pub fn child(pixi: &Path, verb: &str, args: &[OsString]) -> Command {
    let mut command = Command::new(pixi);
    command.arg(verb).args(args);
    command
}

pub fn exit_status(status: ExitStatus) -> ! {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            // Preserve conventional shell signal status without embedding a
            // platform-specific signal library in the wrapper.
            std::process::exit(128 + signal);
        }
    }
    std::process::exit(status.code().unwrap_or(1));
}

pub fn status(mut command: Command) -> miette::Result<ExitStatus> {
    command
        .status()
        .into_diagnostic()
        .wrap_err("starting installed Pixi")
}

pub fn run(command: Command) -> miette::Result<()> {
    let status = status(command)?;
    if !status.success() {
        exit_status(status);
    }
    Ok(())
}

fn capture(mut command: Command) -> miette::Result<Vec<u8>> {
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .into_diagnostic()
        .wrap_err("starting installed Pixi")?;
    if !output.status.success() {
        exit_status(output.status);
    }
    Ok(output.stdout)
}

pub fn help(pixi: &Path, verb: &str) -> miette::Result<cli::NativeHelp> {
    let mut command = child(pixi, verb, &["--help".into()]);
    command.env("NO_COLOR", "1");
    cli::NativeHelp::parse(&String::from_utf8(capture(command)?).into_diagnostic()?)
}

#[derive(Debug, Deserialize)]
pub struct Workspace {
    pub project_info: Option<Project>,
    pub environments_info: Vec<EnvironmentInfo>,
}
#[derive(Debug, Deserialize)]
pub struct Project {
    pub manifest_path: PathBuf,
}
#[derive(Debug, Deserialize)]
pub struct EnvironmentInfo {
    pub name: String,
    pub dependencies: Vec<String>,
    pub pypi_dependencies: Vec<String>,
}
impl EnvironmentInfo {
    pub fn declared(&self) -> Selection {
        self.dependencies
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .chain(
                self.pypi_dependencies
                    .iter()
                    .map(|name| crate::normalize_python_name(name)),
            )
            .collect()
    }
}
impl Workspace {
    pub fn discover(pixi: &Path, args: &[OsString]) -> miette::Result<Self> {
        let mut args = args.to_vec();
        args.push("--json".into());
        serde_json::from_slice(&capture(child(pixi, "info", &args))?)
            .into_diagnostic().wrap_err("reading `pixi info --json`; workspace metadata must include environment dependencies")
    }
    pub fn root(&self) -> miette::Result<&Path> {
        self.project_info
            .as_ref()
            .and_then(|p| p.manifest_path.parent())
            .ok_or_else(|| miette::miette!("Pixi did not discover a workspace"))
    }
    pub fn environment(&self, name: &str) -> miette::Result<&EnvironmentInfo> {
        self.environments_info
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| miette::miette!("unknown environment {name}"))
    }
    pub fn snapshot(&self, state: &State, defaults: &State) -> State {
        State {
            version: 1,
            environments: self
                .environments_info
                .iter()
                .map(|env| {
                    let declared = env.declared();
                    let packages = crate::state::canonical(
                        &state.selection(&env.name, &defaults.selection(&env.name, &declared)),
                        &declared,
                    );
                    (env.name.clone(), Environment { packages })
                })
                .collect::<BTreeMap<_, _>>(),
        }
    }
}

/// Capability names below describe a proposed upstream contract, not features
/// claimed to exist in Pixi 0.86. Never quietly substitute incomplete --only
/// behavior, change the lockfile or manipulate prefix metadata to emulate them.
pub fn require_capabilities(verb: &str, help: &cli::NativeHelp, prune: bool) -> miette::Result<()> {
    let required = if verb == "list" {
        vec!["installed"]
    } else if verb == "tree" {
        vec!["subset-file"]
    } else {
        vec!["subset-file", if prune { "prune" } else { "no-prune" }]
    };
    let missing: Vec<_> = required
        .into_iter()
        .filter(|name| !help.supports(name))
        .map(|name| format!("--{name}"))
        .collect();
    if !missing.is_empty() {
        miette::bail!(
            "installed `pixi {verb}` lacks native subset capabilities: {}. These are proposed upstream options, unavailable in Pixi 0.86. No installation was attempted. See docs/pixi-cli-gaps.md for the required semantics and reproductions",
            missing.join(", ")
        );
    }
    Ok(())
}
