// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
use crate::{
    cli::{Invocation, NativeHelp, Scan},
    locked::Graph,
    pixi::{self, Workspace},
    state::Selection,
};
use miette::IntoDiagnostic;
use rattler_lock::{CondaPackageData, LockedPackage};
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

/// List the locked packages of the subset: the selected roots and their
/// dependencies, whether or not they are currently installed.
pub fn list(
    invocation: &Invocation,
    scan: &Scan,
    help: &NativeHelp,
    workspace: &Workspace,
    name: &str,
    graph: &Graph,
    roots: &Selection,
) -> miette::Result<()> {
    let subset = graph.closure(roots, &Selection::new(), &Selection::new())?;
    let pattern = pattern(scan)?;
    let declared = workspace.environment(name)?.declared();
    let mut metadata: BTreeMap<String, Value> = BTreeMap::new();
    // Each native call re-reads the workspace (seconds on large locks). The
    // default table of binary Conda records is fully described by the lock.
    let local: Option<BTreeMap<String, Value>> = (!json_output(scan)
        && fields(scan)
            .iter()
            .all(|f| LOCAL_FIELDS.contains(&f.as_str())))
    .then(|| {
        subset
            .iter()
            .map(|n| Some((n.clone(), locked_row(graph, n)?)))
            .collect()
    })
    .flatten();
    if let Some(local) = local {
        metadata = local;
    } else if !subset.is_empty() {
        // Native list --no-install describes the full lock; keep the subset only.
        let mut args = scan.project(
            help,
            &[
                "environment",
                "manifest-path",
                "workspace",
                "json",
                "fields",
                "explicit",
                "sort-by",
                "no-install",
            ],
        );
        crate::operations::lock_policy(scan, &mut args);
        args.extend([
            "--manifest-path".into(),
            workspace.manifest()?.as_os_str().to_os_string(),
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
            .filter_map(|value| Some((crate::locked::json_name(&value)?, value)))
            .collect();
    }
    let mut packages = Vec::new();
    for name in subset {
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
        if package.get("kind").is_none() {
            // Native metadata is authoritative; the lock still names the kind.
            package["kind"] = match graph.packages.get(&name) {
                Some(LockedPackage::Pypi(_)) => "pypi",
                _ => "conda",
            }
            .into();
        }
        package["is_explicit"] = declared.contains(&name).into();
        package["in_subset"] = roots.contains(&name).into();
        package["name"] = name.into();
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
        let fields = fields(scan);
        let allowed = help.allowed_values("fields");
        for field in &fields {
            if !allowed.contains(field) {
                miette::bail!("unknown native inventory field {field}");
            }
        }
        print!(
            "{}",
            table(&fields, &packages, crate::cli::use_color(&invocation.args))
        );
    }
    Ok(())
}

const NATIVE_HIGHLIGHT: &str = "Highlighted packages are explicit dependencies.";
const SUBSET_HIGHLIGHT: &str = "Lists the packages of the subset and all their dependencies, as locked, whether or not\nthey are installed.\n\nNames are highlighted in green (Conda) or blue (PyPI). Packages explicitly in the subset\n(see `pixi subset show`) are bold and bright. Dependencies listed in the manifest that are\nonly present as dependencies of the subset use a dark shade, and other packages are plain.";

const TREE_HIGHLIGHT: &str = "In `pixi subset tree`, packages explicitly in the subset (see `pixi subset show`) are bold\nbright green; manifest dependencies that are only present as dependencies of the subset use\na dark shade.";

/// Native `list`/`tree --help` with the subset highlight legend. For list the
/// native legend is replaced; for tree ours is added before the usage line.
pub fn help(invocation: &Invocation) -> miette::Result<()> {
    let verb = invocation.verb.as_str();
    // Help colors ignore --color when captured; clap honors CLICOLOR_FORCE.
    let mut command = pixi::child(&invocation.pixi, verb, &invocation.args);
    if crate::cli::use_color(&invocation.args) {
        command.env("CLICOLOR_FORCE", "1");
    } else {
        command.env("NO_COLOR", "1");
    }
    let native = String::from_utf8(pixi::capture(command)?).into_diagnostic()?;
    let native = native.replacen(&format!("pixi {verb}"), &format!("pixi subset {verb}"), 1);
    let (legend, replaced) = if verb == "list" {
        (SUBSET_HIGHLIGHT, native.contains(NATIVE_HIGHLIGHT))
    } else {
        (TREE_HIGHLIGHT, false)
    };
    if replaced {
        print!("{}", native.replacen(NATIVE_HIGHLIGHT, legend, 1));
    } else if let Some(usage) = native.lines().find(|line| line.contains("Usage:")) {
        print!(
            "{}",
            native.replacen(usage, &format!("{legend}\n\n{usage}"), 1)
        );
    } else {
        // Future help without a usage line: never drop the legend.
        print!("{native}\n{legend}\n");
    }
    Ok(())
}

const LOCAL_FIELDS: [&str; 7] = [
    "name",
    "version",
    "build",
    "size",
    "kind",
    "source",
    "is-explicit",
];

fn fields(scan: &Scan) -> Vec<String> {
    if scan.has("fields") {
        scan.values("fields")
            .into_iter()
            .flat_map(|s| s.split(',').map(str::to_owned).collect::<Vec<_>>())
            .collect()
    } else {
        ["name", "version", "build", "size", "kind", "source"]
            .map(str::to_string)
            .to_vec()
    }
}

/// Default table columns of a binary Conda record, read from the lock alone.
/// Source and PyPI records return None: native metadata describes those.
fn locked_row(graph: &Graph, name: &str) -> Option<Value> {
    let Some(LockedPackage::Conda(CondaPackageData::Binary(data))) = graph.packages.get(name)
    else {
        return None;
    };
    let record = &data.package_record;
    Some(json!({
        "version": record.version.to_string(),
        "build": record.build,
        "size_bytes": record.size?,
        "kind": "conda",
        "source": data.channel.as_ref()?.to_string().trim_end_matches('/'),
    }))
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// Aligned table in the layout and colors of native `pixi list`.
fn table(fields: &[String], packages: &[Value], color: bool) -> String {
    let paint = |text: &str, code: &str| {
        if color && !text.is_empty() {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    };
    let rows: Vec<Vec<String>> = packages
        .iter()
        .map(|package| {
            fields
                .iter()
                .map(|field| match field.as_str() {
                    "size" => package["size_bytes"]
                        .as_u64()
                        .map(human_size)
                        .unwrap_or_default(),
                    "is-editable" => cell(package.get("is_editable")),
                    field => cell(package.get(field.replace('-', "_"))),
                })
                .collect()
        })
        .collect();
    let titles: Vec<String> = fields
        .iter()
        .map(|field| {
            field
                .split('-')
                .map(|word| {
                    let mut chars = word.chars();
                    chars.next().map_or(String::new(), |first| {
                        first.to_uppercase().chain(chars).collect()
                    })
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let widths: Vec<usize> = (0..fields.len())
        .map(|column| {
            rows.iter()
                .map(|row| row[column].chars().count())
                .chain([titles[column].chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = String::new();
    let mut line = |cells: Vec<(String, String)>| {
        // (plain, styled) pairs: pad by the plain width, never by escape codes.
        let last = cells.len().saturating_sub(1);
        let mut text = String::new();
        for (column, (plain, styled)) in cells.into_iter().enumerate() {
            let pad = " ".repeat(widths[column] - plain.chars().count());
            if fields[column] == "size" {
                text.push_str(&format!("{pad}{styled}"));
            } else if column == last {
                text.push_str(&styled);
            } else {
                text.push_str(&format!("{styled}{pad}"));
            }
            if column != last {
                text.push_str("  ");
            }
        }
        out.push_str(text.trim_end());
        out.push('\n');
    };
    line(
        titles
            .iter()
            .map(|title| (title.clone(), paint(title, "36;1")))
            .collect(),
    );
    for (row, package) in rows.iter().zip(packages) {
        line(
            row.iter()
                .zip(fields)
                .map(|(value, field)| {
                    let styled = match field.as_str() {
                        // Green/blue keep their native meaning (explicit Conda/PyPI
                        // dependency). The subset selection is the bold bright
                        // shade; other explicit dependencies a dark one. These are
                        // fixed 256-color entries: the 16 theme colors made green
                        // and bright green nearly identical in some terminals.
                        "name" => name_code(package, package["kind"] == "pypi")
                            .map_or_else(|| value.clone(), |code| paint(value, code)),
                        "kind" if value == "conda" => paint(value, "32"),
                        "kind" => paint(value, "34"),
                        _ => value.clone(),
                    };
                    (value.clone(), styled)
                })
                .collect(),
        );
    }
    out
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
                        // Native names are not normalized: match -, _ and . alike.
                        .map(|r| regex::escape(r).replace("\\-", "[-_.]+"))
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
    trees.retain_mut(|node| filter(node, &allowed, roots));
    if json_output(scan) {
        println!(
            "{}",
            serde_json::to_string_pretty(&trees).into_diagnostic()?
        );
    } else {
        let color = crate::cli::use_color(&invocation.args);
        let mut out = String::new();
        if scan.has("invert") {
            // Native inverted trees: one unconnected root per block.
            for tree in &trees {
                out.push('\n');
                out.push_str(&node_label(tree, color));
                out.push('\n');
                render_children(tree, "", color, &mut out);
            }
        } else {
            render_nodes(&trees, "", color, &mut out);
        }
        print!("{out}");
    }
    Ok(())
}
/// Keep only subset packages and mark the ones explicitly in the subset.
fn filter(node: &mut Value, allowed: &Selection, roots: &Selection) -> bool {
    let Some(name) = crate::locked::json_name(node).filter(|name| allowed.contains(name)) else {
        return false;
    };
    node["in_subset"] = roots.contains(&name).into();
    for key in ["dependencies", "required_by"] {
        if let Some(children) = node[key].as_array_mut() {
            children.retain_mut(|child| filter(child, allowed, roots));
        }
    }
    true
}
/// Name highlight shared by list and tree: bold bright green/blue for packages
/// explicitly in the subset, dark green/blue for other explicit dependencies.
fn name_code(package: &Value, pypi: bool) -> Option<&'static str> {
    if package["in_subset"] == true {
        Some(if pypi { "1;38;5;39" } else { "1;38;5;46" })
    } else if package["is_explicit"] == true {
        Some(if pypi { "38;5;26" } else { "38;5;28" })
    } else {
        None
    }
}
/// One node in native `pixi tree` layout: highlighted explicit names, yellow
/// Conda / blue PyPI versions, cyan extras and `(*)` for deduplicated subtrees.
fn node_label(node: &Value, color: bool) -> String {
    let paint = |text: &str, code: &str| {
        if color && !text.is_empty() {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    };
    let name = cell(node.get("name"));
    // Native tree marks every explicit name green; the kind colors the version.
    let mut label = name_code(node, false).map_or_else(|| name.clone(), |code| paint(&name, code));
    let version = cell(node.get("version"));
    if !version.is_empty() {
        let code = if node["kind"] == "pypi" { "34" } else { "33" };
        label.push_str(&format!(" {}", paint(&version, code)));
    }
    let extras = cell(node.get("via_extras"));
    if !extras.is_empty() {
        label.push_str(&format!(" {}", paint(&format!("[{extras}]"), "36")));
    }
    if node["is_deduplicated"] == true {
        label.push_str(" (*)");
    }
    label
}
fn render_children(node: &Value, prefix: &str, color: bool, out: &mut String) {
    for key in ["dependencies", "required_by"] {
        if let Some(children) = node[key].as_array() {
            render_nodes(children, prefix, color, out);
        }
    }
}
fn render_nodes(nodes: &[Value], prefix: &str, color: bool, out: &mut String) {
    for (index, node) in nodes.iter().enumerate() {
        let last = index + 1 == nodes.len();
        out.push_str(&format!(
            "{prefix}{} {}\n",
            if last { "└──" } else { "├──" },
            node_label(node, color)
        ));
        let next = format!("{prefix}{}", if last { "    " } else { "│   " });
        render_children(node, &next, color, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_native_layout() {
        let fields: Vec<String> = ["name", "version", "size", "kind"]
            .map(str::to_string)
            .to_vec();
        let packages = [
            json!({"name": "libzlib", "version": "1.3.2", "size_bytes": 64244, "kind": "conda", "in_subset": false, "is_explicit": true}),
            json!({"name": "zlib", "version": "1.3.2", "size_bytes": 1059061, "kind": "conda", "in_subset": true, "is_explicit": false}),
            json!({"name": "demo", "version": "1.0", "kind": "pypi", "in_subset": true}),
        ];
        let plain = table(&fields, &packages, false);
        assert_eq!(
            plain,
            "Name     Version       Size  Kind\n\
             libzlib  1.3.2    62.74 KiB  conda\n\
             zlib     1.3.2     1.01 MiB  conda\n\
             demo     1.0                 pypi\n"
        );
        let colored = table(&fields, &packages, true);
        assert!(colored.contains("\x1b[1;38;5;46mzlib\x1b[0m"));
        assert!(colored.contains("\x1b[1;38;5;39mdemo\x1b[0m"));
        assert!(colored.contains("\x1b[38;5;28mlibzlib\x1b[0m"));
        let ansi = Regex::new(r"\x1b\[[0-9;]*m").unwrap();
        assert_eq!(ansi.replace_all(&colored, ""), plain);
        assert_eq!(human_size(512), "512 B");
    }

    #[test]
    fn tree_matches_native_style() {
        let trees = vec![
            json!({"name": "xz", "version": "5.8.5", "kind": "conda", "is_explicit": true, "in_subset": true,
            "dependencies": [
                {"name": "libgcc", "version": "16.2.0", "kind": "conda", "is_deduplicated": true},
                {"name": "demo", "version": "1.0", "kind": "pypi", "via_extras": ["cli"]}
            ]}),
            json!({"name": "zlib", "version": "1.3.2", "kind": "conda", "is_explicit": true}),
        ];
        let mut plain = String::new();
        render_nodes(&trees, "", false, &mut plain);
        assert_eq!(
            plain,
            "├── xz 5.8.5\n\
             │   ├── libgcc 16.2.0 (*)\n\
             │   └── demo 1.0 [cli]\n\
             └── zlib 1.3.2\n"
        );
        let mut colored = String::new();
        render_nodes(&trees, "", true, &mut colored);
        assert!(colored.contains("\x1b[1;38;5;46mxz\x1b[0m \x1b[33m5.8.5\x1b[0m"));
        assert!(colored.contains("\x1b[38;5;28mzlib\x1b[0m"));
        assert!(colored.contains("demo \x1b[34m1.0\x1b[0m \x1b[36m[cli]\x1b[0m"));
    }
}
