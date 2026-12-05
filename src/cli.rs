// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause

//! Reuse Pixi's CLI definitions, including aliases, validation and value parsers.
use clap::{Arg, ArgAction, ArgMatches, Args, Command, CommandFactory, Subcommand};
use std::{collections::BTreeSet, ffi::OsString, path::PathBuf};

pub const WRAPPED: [&str; 6] = ["install", "run", "shell", "shell-hook", "list", "tree"];

#[derive(Debug, Subcommand)]
enum Management {
    /// Include declared dependency roots without installing anything.
    Include(Packages),
    /// Remove explicit roots without uninstalling anything.
    Exclude(Packages),
    /// Restore the workspace-defined default selection.
    Reset,
    /// Show explicit roots, rather than the materialized dependency closure.
    Show {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Packages {
    #[arg(num_args = 1..)]
    packages: Vec<String>,
    #[arg(long)]
    all: bool,
}

pub fn command() -> Command {
    let mut command = pixi_cli::GlobalOptions::augment_args(
        Command::new("pixi-subset")
            .version(env!("CARGO_PKG_VERSION"))
            .about("Persistent checkout-local selections for Pixi")
            .disable_help_flag(true)
            .subcommand_required(true)
            .arg(
                Arg::new("pixi")
                    .long("pixi")
                    .global(true)
                    .default_value("pixi")
                    .help("Pixi executable used for delegated commands"),
            )
            .arg(
                Arg::new("manifest_path")
                    .long("manifest-path")
                    .short('m')
                    .global(true)
                    .value_parser(clap::value_parser!(PathBuf))
                    .conflicts_with("workspace"),
            )
            .arg(
                Arg::new("workspace")
                    .long("workspace")
                    .short('w')
                    .global(true),
            )
            .arg(
                Arg::new("environment")
                    .long("environment")
                    .short('e')
                    .global(true)
                    .action(ArgAction::Append),
            ),
    );
    command = Management::augment_subcommands(command);
    let native = pixi_cli::Args::command();
    for name in WRAPPED {
        let mut verb = native
            .find_subcommand(name)
            .expect("wrapped Pixi verb")
            .clone();
        if ["install", "run", "shell", "shell-hook"].contains(&name) {
            verb = verb.arg(
                Arg::new("prune")
                    .long("prune")
                    .action(ArgAction::SetTrue)
                    .help("Remove installed packages outside the selected dependency closure"),
            );
        }
        command = command.subcommand(verb);
    }
    command
}

pub fn values(matches: &ArgMatches, id: &str) -> Vec<OsString> {
    matches
        .try_get_raw(id)
        .ok()
        .flatten()
        .map(|values| values.map(OsString::from).collect())
        .unwrap_or_default()
}

pub fn value(matches: &ArgMatches, id: &str) -> Option<String> {
    values(matches, id)
        .first()
        .map(|v| v.to_string_lossy().into_owned())
}

pub fn flag(matches: &ArgMatches, id: &str) -> bool {
    matches
        .try_get_one::<bool>(id)
        .ok()
        .flatten()
        .copied()
        .unwrap_or(false)
}

/// Canonicalize option spellings without rebuilding a hand-maintained parser.
/// Preserve individual OsString values and the run command's argument boundary.
/// Default/env values stay with Pixi's own defaults and inherited environment.
pub fn forward(verb: &str, matches: &ArgMatches, excluded: &[&str]) -> Vec<OsString> {
    let mut native = pixi_cli::Args::command();
    native.build();
    let command = native.find_subcommand(verb).expect("wrapped Pixi verb");
    let mut result = Vec::new();
    let mut positionals = Vec::new();
    let mut seen = BTreeSet::new();
    for arg in command.get_arguments().chain(native.get_arguments()) {
        let id = arg.get_id().as_str();
        if !seen.insert(id.to_string())
            || excluded.contains(&id)
            || !matches.try_contains_id(id).unwrap_or(false)
            || matches.value_source(id) != Some(clap::parser::ValueSource::CommandLine)
        {
            continue;
        }
        if let Some(index) = arg.get_index() {
            positionals.push((index, values(matches, id)));
            continue;
        }
        let spelling = if let Some(long) = arg.get_long() {
            format!("--{long}")
        } else if let Some(short) = arg.get_short() {
            format!("-{short}")
        } else {
            continue;
        };
        match arg.get_action() {
            ArgAction::SetTrue | ArgAction::SetFalse => result.push(spelling.into()),
            ArgAction::Count => {
                let count = matches
                    .try_get_one::<u8>(id)
                    .ok()
                    .flatten()
                    .copied()
                    .unwrap_or(0);
                result.extend((0..count).map(|_| OsString::from(&spelling)));
            }
            ArgAction::Set | ArgAction::Append => {
                for value in values(matches, id) {
                    // = works for both optional values requiring equality and
                    // ordinary scalar/repeated options, including commas split
                    // by Pixi's value delimiter parser.
                    let mut option = OsString::from(format!("{spelling}="));
                    option.push(value);
                    result.push(option);
                }
            }
            _ => {}
        }
    }
    positionals.sort_by_key(|(index, _)| *index);
    if positionals.iter().any(|(_, values)| !values.is_empty()) {
        result.push("--".into());
        for (_, values) in positionals {
            result.extend(values);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parser_is_consistent() {
        command().debug_assert();
    }
    #[test]
    fn retains_native_options_and_command_boundary() {
        let m = command()
            .try_get_matches_from([
                "subset",
                "run",
                "--offline=false",
                "--no-install",
                "--color=never",
                "echo",
                "-e",
                "hello",
                "--prune",
            ])
            .unwrap();
        let (_, run) = m.subcommand().unwrap();
        let forwarded = forward("run", run, &[]);
        assert!(forwarded.contains(&"--offline=false".into()));
        let boundary = forwarded.iter().position(|v| v == "--").unwrap();
        assert_eq!(
            &forwarded[boundary + 1..],
            ["echo", "-e", "hello", "--prune"]
        );
        assert!(!flag(run, "prune"));
    }
    #[test]
    fn accepts_upstream_filters_and_aliases() {
        for argv in [
            vec![
                "subset", "install", "-e", "default", "-e", "dev", "--only", "a", "--skip", "b",
            ],
            vec!["subset", "list", "--json-pretty", "-x", "a.*"],
            vec!["subset", "tree", "--json", "--invert", "a"],
            vec![
                "subset",
                "shell",
                "--no-completions",
                "--change-ps1=false",
                "--as-is",
            ],
        ] {
            assert!(command().try_get_matches_from(argv).is_ok());
        }
    }
    #[test]
    fn forwarding_round_trips_native_values_for_every_verb() {
        let invocations = [
            vec![
                "install",
                "-e",
                "default",
                "-e",
                "dev",
                "--only",
                "a",
                "--only",
                "b",
                "--skip",
                "c",
                "--offline=false",
                "--tls-no-verify",
                "--no-hard-links",
            ],
            vec![
                "run",
                "--clean-env",
                "--skip-deps",
                "--templated",
                "--executable",
                "-vv",
                "--color=never",
                "echo",
                "two words",
                "--only",
                "-e",
            ],
            vec![
                "shell",
                "--change-ps1=false",
                "--no-completions",
                "--force-activate",
            ],
            vec![
                "shell-hook",
                "--shell",
                "bash",
                "--use-environment-activation-cache",
            ],
            vec![
                "list",
                "--fields",
                "name,version,build",
                "--sort-by",
                "size",
                "-x",
                "a.*",
            ],
            vec!["tree", "--json", "--invert", "a.*"],
        ];
        for invocation in invocations {
            let verb = invocation[0];
            let parsed = command()
                .try_get_matches_from(std::iter::once("subset").chain(invocation))
                .unwrap();
            let (_, args) = parsed.subcommand().unwrap();
            let forwarded = forward(verb, args, &[]);
            let mut definition = pixi_cli::Args::command();
            definition.build();
            let native = definition
                .clone()
                .try_get_matches_from(
                    [OsString::from("pixi"), OsString::from(verb)]
                        .into_iter()
                        .chain(forwarded),
                )
                .unwrap();
            let (_, native_args) = native.subcommand().unwrap();
            for id in args.ids() {
                let id = id.as_str();
                let is_argument = definition
                    .find_subcommand(verb)
                    .unwrap()
                    .get_arguments()
                    .chain(definition.get_arguments())
                    .any(|arg| arg.get_id() == id);
                if is_argument
                    && args.value_source(id) == Some(clap::parser::ValueSource::CommandLine)
                    && native_args.try_contains_id(id).unwrap_or(false)
                {
                    assert_eq!(values(args, id), values(native_args, id), "{verb}: {id}");
                }
            }
        }
    }

    #[test]
    fn selection_args_remain_exclusive() {
        assert!(
            command()
                .try_get_matches_from(["subset", "include", "--all", "a"])
                .is_err()
        );
        assert!(
            command()
                .try_get_matches_from(["subset", "exclude"])
                .is_err()
        );
    }
}
