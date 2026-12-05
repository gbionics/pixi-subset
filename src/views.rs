// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
use crate::{
    cli::{Invocation, NativeHelp, Scan},
    locked::{self, Graph},
    pixi::{self, Workspace},
    state::Selection,
};
use miette::IntoDiagnostic;
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::BTreeMap, ffi::OsString};

fn pattern(scan: &Scan) -> miette::Result<Option<Regex>> {
    if scan.positionals.len() > 1 {
        miette::bail!("expected at most one package regex");
    }
    scan.positionals
        .first()
        .map(|value| Regex::new(&value.to_string_lossy()).into_diagnostic())
        .transpose()
}
fn json_output(scan: &Scan) -> bool {
    scan.has("json") || scan.has("json-pretty")
}
fn cell(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| cell(Some(v)))
            .collect::<Vec<_>>()
            .join(", "),
        Some(value) => value.to_string(),
    }
}

pub fn list(
    invocation: &Invocation,
    scan: &Scan,
    help: &NativeHelp,
    workspace: &Workspace,
    name: &str,
) -> miette::Result<()> {
    let environment = workspace.environment(name)?;
    let prefix = environment.prefix()?;
    let inventory = locked::inventory(prefix)?;
    let distributions = crate::distributions::inventory(prefix, &inventory)?;
    let pattern = pattern(scan)?;
    let declared = environment.declared();
    let mut metadata: BTreeMap<String, Value> = BTreeMap::new();
    if !inventory.is_empty() && workspace.root()?.join("pixi.lock").exists() {
        let mut args = scan.project(
            help,
            &[
                "environment",
                "manifest-path",
                "workspace",
                "json",
                "fields",
                "explicit",
                "no-install",
            ],
        );
        crate::operations::lock_policy(scan, &mut args);
        args.extend([
            "--manifest-path".into(),
            workspace
                .project_info
                .as_ref()
                .unwrap()
                .manifest_path
                .as_os_str()
                .to_os_string(),
            "--environment".into(),
            name.into(),
            "--json".into(),
            "--no-install".into(),
        ]);
        let values: Vec<Value> = serde_json::from_slice(&pixi::capture(pixi::child(
            &invocation.pixi,
            "list",
            &args,
        ))?)
        .into_diagnostic()?;
        metadata = values
            .into_iter()
            .filter_map(|value| Some((value["name"].as_str()?.to_string(), value)))
            .collect();
    }
    let mut packages = Vec::new();
    for (name, record) in inventory {
        if pattern
            .as_ref()
            .is_some_and(|pattern| !pattern.is_match(&name))
        {
            continue;
        }
        if scan.has("explicit") && !declared.contains(&name) {
            continue;
        }
        let mut package = metadata.remove(&name).unwrap_or_else(|| json!({}));
        let actual = serde_json::to_value(&record.repodata_record).into_diagnostic()?;
        for (key, value) in actual.as_object().unwrap() {
            package[key] = value.clone();
        }
        package["name"] = name.clone().into();
        package["version"] = record
            .repodata_record
            .package_record
            .version
            .to_string()
            .into();
        package["kind"] = "conda".into();
        package["is_explicit"] = declared.contains(&name).into();
        package["size_bytes"] = actual["size"].clone();
        package["file_name"] = actual["fn"].clone();
        package["source"] = actual["channel"].clone();
        packages.push(package);
    }
    for distribution in distributions.into_values().filter(|p| !p.conda_owned) {
        if pattern
            .as_ref()
            .is_some_and(|p| !p.is_match(&distribution.name))
        {
            continue;
        }
        if scan.has("explicit") && !declared.contains(&distribution.name) {
            continue;
        }
        let mut package = metadata
            .remove(&distribution.name)
            .unwrap_or_else(|| json!({}));
        if package["version"]
            .as_str()
            .is_some_and(|v| v != distribution.version)
        {
            package = json!({});
        }
        package["name"] = distribution.name.clone().into();
        package["version"] = distribution.version.into();
        package["kind"] = "pypi".into();
        package["is_explicit"] = declared.contains(&distribution.name).into();
        packages.push(package);
    }
    let sort = scan.value("sort-by").unwrap_or_else(|| "name".into());
    match sort.as_str() {
        "name" => packages.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str())),
        "kind" => packages.sort_by(|a, b| {
            a["kind"]
                .as_str()
                .cmp(&b["kind"].as_str())
                .then(a["name"].as_str().cmp(&b["name"].as_str()))
        }),
        "size" => packages.sort_by(|a, b| {
            b["size_bytes"]
                .as_u64()
                .cmp(&a["size_bytes"].as_u64())
                .then(a["name"].as_str().cmp(&b["name"].as_str()))
        }),
        _ => {
            miette::bail!("unsupported inventory sort {sort}");
        }
    }
    if json_output(scan) {
        if scan.has("fields") {
            miette::bail!("--fields conflicts with --json");
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&packages).into_diagnostic()?
        );
    } else {
        let fields: Vec<_> = if scan.has("fields") {
            scan.values("fields")
                .into_iter()
                .flat_map(|s| s.split(',').map(str::to_owned).collect::<Vec<_>>())
                .collect()
        } else {
            ["name", "version", "build", "size", "kind", "source"]
                .map(str::to_string)
                .to_vec()
        };
        let allowed = help.allowed_values("fields");
        for field in &fields {
            if !allowed.contains(field) {
                miette::bail!("unknown native inventory field {field}");
            }
        }
        for package in packages {
            println!(
                "{}",
                fields
                    .iter()
                    .map(|field| {
                        let key = match field.as_str() {
                            "size" => "size_bytes".into(),
                            "is-editable" => "is_editable".into(),
                            field => field.replace('-', "_"),
                        };
                        cell(package.get(&key))
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            );
        }
    }
    Ok(())
}

pub fn tree(
    invocation: &Invocation,
    scan: &Scan,
    help: &NativeHelp,
    workspace: &Workspace,
    name: &str,
    graph: &Graph,
    roots: &Selection,
) -> miette::Result<()> {
    let allowed = graph.closure(roots, &Selection::new(), &Selection::new())?;
    let _ = pattern(scan)?;
    if roots.is_empty() {
        if json_output(scan) {
            println!("[]");
        }
        return Ok(());
    }
    let mut args = scan.project(
        help,
        &[
            "environment",
            "manifest-path",
            "workspace",
            "json",
            "no-install",
        ],
    );
    crate::operations::lock_policy(scan, &mut args);
    args.extend([
        "--manifest-path".into(),
        workspace
            .project_info
            .as_ref()
            .unwrap()
            .manifest_path
            .as_os_str()
            .to_os_string(),
        "--environment".into(),
        name.into(),
        "--json".into(),
        "--no-install".into(),
    ]);
    let regex = scan.positionals.first().cloned().or_else(|| {
        if scan.has("invert") {
            None
        } else {
            Some(
                format!(
                    "^(?:{})$",
                    roots
                        .iter()
                        .map(|r| regex::escape(r))
                        .collect::<Vec<_>>()
                        .join("|")
                )
                .into(),
            )
        }
    });
    if let Some(regex) = regex {
        args.extend([OsString::from("--"), regex]);
    }
    let mut trees: Vec<Value> = serde_json::from_slice(&pixi::capture(pixi::child(
        &invocation.pixi,
        "tree",
        &args,
    ))?)
    .into_diagnostic()?;
    trees.retain_mut(|node| filter(node, &allowed));
    if json_output(scan) {
        println!(
            "{}",
            serde_json::to_string_pretty(&trees).into_diagnostic()?
        );
    } else {
        for tree in trees {
            print_tree(&tree, "", true, true);
        }
    }
    Ok(())
}
fn filter(node: &mut Value, allowed: &Selection) -> bool {
    if !node["name"]
        .as_str()
        .is_some_and(|name| allowed.contains(name))
    {
        return false;
    }
    for key in ["dependencies", "required_by"] {
        if let Some(children) = node[key].as_array_mut() {
            children.retain_mut(|child| filter(child, allowed));
        }
    }
    true
}
fn print_tree(node: &Value, prefix: &str, last: bool, root: bool) {
    println!(
        "{}{}{} {}",
        prefix,
        if root {
            ""
        } else if last {
            "└── "
        } else {
            "├── "
        },
        cell(node.get("name")),
        cell(node.get("version"))
    );
    let next = format!(
        "{}{}",
        prefix,
        if root {
            ""
        } else if last {
            "    "
        } else {
            "│   "
        }
    );
    for key in ["dependencies", "required_by"] {
        if let Some(children) = node[key].as_array() {
            for (index, child) in children.iter().enumerate() {
                print_tree(child, &next, index + 1 == children.len(), false);
            }
        }
    }
}
