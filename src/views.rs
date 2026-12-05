// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
//! Delegate metadata/tree generation to Pixi, then constrain it to the relevant
//! installed inventory or selected graph before rendering.
use crate::{cli, state::Selection};
use clap::ArgMatches;
use miette::{Context, IntoDiagnostic};
use pixi_manifest::PixiPlatformName;
use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Stdio},
};

fn capture(mut command: Command) -> miette::Result<Value> {
    tracing::debug!(?command, "querying Pixi");
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .into_diagnostic()
        .wrap_err("starting Pixi")?;
    if !output.status.success() {
        crate::exit_status(output.status);
    }
    serde_json::from_slice(&output.stdout)
        .into_diagnostic()
        .wrap_err("reading Pixi JSON output")
}

fn regex(args: &ArgMatches) -> miette::Result<Option<regex::Regex>> {
    cli::value(args, "regex")
        .map(|pattern| regex::Regex::new(&pattern).into_diagnostic())
        .transpose()
}

fn cell(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| cell(Some(value)))
            .collect::<Vec<_>>()
            .join(", "),
        Some(other) => other.to_string(),
    }
}

pub fn list(
    pixi: &Path,
    args: &ArgMatches,
    manifest: &Path,
    name: &str,
    prefix: &Path,
    declared: &Selection,
) -> miette::Result<()> {
    let pattern = regex(args)?;
    let inventory = crate::installed(prefix)?;
    let mut metadata = if inventory.is_empty() {
        Vec::new()
    } else {
        let mut command = crate::child(
            pixi,
            "list",
            args,
            manifest,
            name,
            &[
                "regex",
                "json",
                "fields",
                "sort_by",
                "explicit",
                "no_install",
            ],
        );
        command.args(["--json", "--no-install"]);
        if !cli::flag(args, "locked") && !cli::flag(args, "frozen") {
            command.arg("--frozen");
        }
        capture(command)?
            .as_array()
            .cloned()
            .ok_or_else(|| miette::miette!("expected a Pixi package array"))?
    };
    let mut records = std::collections::HashMap::new();
    for path in crate::entries(&prefix.join("conda-meta"))? {
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let record: Value = serde_json::from_reader(std::fs::File::open(path).into_diagnostic()?)
            .into_diagnostic()?;
        if let Some(name) = record["name"].as_str() {
            records.insert(name.to_string(), record);
        }
    }
    let mut packages = Vec::new();
    for installed in inventory {
        if pattern
            .as_ref()
            .is_some_and(|pattern| !pattern.is_match(&installed.name))
        {
            continue;
        }
        let explicit = declared.contains(&installed.name);
        if cli::flag(args, "explicit") && !explicit {
            continue;
        }
        let mut package = metadata
            .iter_mut()
            .find(|p| p["name"] == installed.name && p["kind"] == installed.kind)
            .map(Value::take)
            .unwrap_or_else(|| json!({}));
        // Metadata in the prefix takes precedence over a different locked version.
        if installed.kind == "conda"
            && let Some(record) = records.get(&installed.name)
        {
            for key in [
                "build",
                "build_number",
                "license",
                "license_family",
                "md5",
                "sha256",
                "arch",
                "platform",
                "subdir",
                "timestamp",
                "noarch",
                "url",
                "constrains",
                "depends",
                "track_features",
            ] {
                if let Some(value) = record.get(key) {
                    package[key] = value.clone();
                }
            }
            if let Some(value) = record.get("size") {
                package["size_bytes"] = value.clone();
            }
            if let Some(value) = record.get("fn") {
                package["file_name"] = value.clone();
            }
            if let Some(value) = record.get("channel") {
                package["source"] = value.clone();
            }
        }
        package["name"] = installed.name.into();
        package["version"] = installed.version.into();
        package["kind"] = installed.kind.into();
        package["is_explicit"] = explicit.into();
        packages.push(package);
    }
    let sort_by = cli::value(args, "sort_by").unwrap_or_else(|| "name".into());
    packages.sort_by(|a, b| match sort_by.as_str() {
        "size" => a["size_bytes"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&b["size_bytes"].as_u64().unwrap_or(0)),
        "kind" => cell(a.get("kind")).cmp(&cell(b.get("kind"))),
        _ => cell(a.get("name")).cmp(&cell(b.get("name"))),
    });
    if cli::flag(args, "json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&packages).into_diagnostic()?
        );
    } else {
        let fields = cli::values(args, "fields");
        for package in packages {
            println!(
                "{}",
                fields
                    .iter()
                    .map(|field| {
                        let key = field.to_string_lossy().replace('-', "_");
                        cell(package.get(if key == "size" { "size_bytes" } else { &key }))
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            );
        }
    }
    Ok(())
}

fn restrict(nodes: &mut Vec<Value>, allowed: &Selection, children: &str) {
    nodes.retain(|node| {
        node["name"]
            .as_str()
            .is_some_and(|name| allowed.contains(name))
    });
    for node in nodes {
        if let Some(nodes) = node[children].as_array_mut() {
            restrict(nodes, allowed, children);
        }
    }
}

fn print_tree(nodes: &[Value], prefix: &str, children: &str) {
    for (index, node) in nodes.iter().enumerate() {
        let last = index + 1 == nodes.len();
        let edge = if prefix.is_empty() {
            ""
        } else if last {
            "└── "
        } else {
            "├── "
        };
        let repeated = if node["is_deduplicated"].as_bool() == Some(true) {
            " (*)"
        } else {
            ""
        };
        println!(
            "{prefix}{edge}{} {}{repeated}",
            cell(node.get("name")),
            cell(node.get("version"))
        );
        if let Some(nodes) = node[children].as_array() {
            let next = if prefix.is_empty() {
                " ".into()
            } else {
                format!("{prefix}{}", if last { "    " } else { "│   " })
            };
            print_tree(nodes, &next, children);
        }
    }
}

pub fn tree(
    pixi: &Path,
    args: &ArgMatches,
    workspace: &pixi_core::Workspace,
    name: &str,
    selected: &Selection,
    target: Option<&PixiPlatformName>,
) -> miette::Result<()> {
    let pattern = regex(args)?;
    let env = workspace.environment_from_name_or_env_var(Some(name.into()))?;
    let platform =
        crate::platform(&env, target).ok_or_else(|| miette::miette!("no platform for {name}"))?;
    let lock = rattler_lock::LockFile::from_path(&workspace.lock_file_path()).into_diagnostic()?;
    let locked_platform = pixi_core::lock_file::resolve_lock_platform_for(&lock, platform)
        .ok_or_else(|| miette::miette!("missing locked platform"))?;
    let narrow = crate::install::narrow(
        &lock,
        name,
        locked_platform.name().as_str(),
        selected,
        workspace.root(),
    )?;
    let e = narrow.environment(name).unwrap();
    let allowed: Selection = e
        .packages(narrow.platform(locked_platform.name().as_str()).unwrap())
        .into_iter()
        .flatten()
        .map(|p| p.name().to_string())
        .collect();
    let invert = cli::flag(args, "invert");
    let matches = |name: &&String| {
        pattern
            .as_ref()
            .is_none_or(|pattern| pattern.is_match(name))
    };
    let mut roots: Selection = if invert {
        allowed.iter().filter(matches).cloned().collect()
    } else {
        selected.iter().filter(matches).cloned().collect()
    };
    if roots.is_empty() && pattern.is_some() && !invert {
        roots = allowed.iter().filter(matches).cloned().collect();
    }
    let mut nodes = if roots.is_empty() {
        Vec::new()
    } else {
        let mut command = crate::child(
            pixi,
            "tree",
            args,
            &workspace.workspace.provenance.path,
            name,
            &["regex", "json", "no_install"],
        );
        command.args(["--json", "--no-install"]);
        if !cli::flag(args, "locked") && !cli::flag(args, "frozen") {
            command.arg("--frozen");
        }
        let pattern = format!(
            "^({})$",
            roots
                .iter()
                .map(|name| regex::escape(name))
                .collect::<Vec<_>>()
                .join("|")
        );
        command.arg("--").arg(pattern);
        capture(command)?
            .as_array()
            .cloned()
            .ok_or_else(|| miette::miette!("expected a Pixi tree array"))?
    };
    let children = if invert {
        "required_by"
    } else {
        "dependencies"
    };
    restrict(&mut nodes, &allowed, children);
    if cli::flag(args, "json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&nodes).into_diagnostic()?
        );
    } else {
        print_tree(&nodes, "", children);
    }
    Ok(())
}
