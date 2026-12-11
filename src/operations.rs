// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
//! Materialization remains a native Pixi subprocess, with read-only planning and
//! postconditions. No installation, metadata invalidation or lock rewriting here.
use crate::{
    cli::{Invocation, Scan},
    locked::{self, Graph},
    pixi::{self, Workspace},
    state::{self, Selection, State},
};
use miette::{Context, IntoDiagnostic};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    path::PathBuf,
};

pub struct Plan {
    pub name: String,
    pub prefix: PathBuf,
    pub roots: Selection,
}

pub fn environment_name(scan: &Scan, workspace: &Workspace) -> String {
    scan.value("environment")
        .unwrap_or_else(|| workspace.default_environment())
}

pub fn selected(
    workspace: &Workspace,
    state: &State,
    defaults: &State,
    name: &str,
    scan: &Scan,
    pixi_executable: &std::path::Path,
) -> miette::Result<(Graph, Selection)> {
    let environment = workspace.environment(name)?;
    let requested = scan.value("platform");
    let platform = environment.platform(requested.as_deref())?;
    // Native info roots describe its selected platform, not an arbitrary target.
    if environment
        .selected_platform
        .as_ref()
        .is_none_or(|p| p.name != platform.name)
        && !state.environments.contains_key(name)
        && !defaults.environments.contains_key(name)
    {
        miette::bail!(
            "target-platform defaults cannot be inferred from host-platform `pixi info`; save an explicit selection for {name} first"
        );
    }
    let mut graph = Graph::load(&workspace.root()?.join("pixi.lock"), name, &platform.name)?;
    let declared = environment.declared();
    // Any locked package of the environment may be in the subset, including
    // transitive dependencies that the manifest does not declare.
    let available = graph.names();
    let (roots, skipped) = state::resolve(state, defaults, name, &declared, &available);
    state::warn_skipped(&skipped, name);
    let roots = state::canonical(&roots, &available);
    state::validate(&roots, &graph.names())?;
    // Conda records never depend on PyPI records, so PyPI packages are only
    // reachable from PyPI roots; skip the (slow) native export otherwise.
    if roots.iter().any(|root| graph.is_pypi(root)) {
        // Pixi's public tree export owns marker/extras interpretation. Do not
        // import its internal crates or reimplement its PyPI marker environment.
        let mut args = scan.discovery();
        args.extend([
            "--environment".into(),
            name.into(),
            "--platform".into(),
            platform.name.clone().into(),
            "--json".into(),
            "--no-install".into(),
        ]);
        lock_policy(scan, &mut args);
        let trees: Vec<Value> =
            serde_json::from_slice(&pixi::capture(pixi::child(pixi_executable, "tree", &args))?)
                .into_diagnostic()?;
        fn edges(node: &Value, result: &mut BTreeMap<String, Selection>) {
            if let Some(name) = locked::json_name(node) {
                let adjacent = result.entry(name.to_string()).or_default();
                for child in node["dependencies"].as_array().into_iter().flatten() {
                    if let Some(name) = locked::json_name(child) {
                        adjacent.insert(name.to_string());
                    }
                }
            }
            for child in node["dependencies"].as_array().into_iter().flatten() {
                edges(child, result);
            }
        }
        for tree in trees {
            edges(&tree, &mut graph.pypi_edges);
        }
    }
    Ok((graph, roots))
}

fn make_plan(
    workspace: &Workspace,
    state: &State,
    defaults: &State,
    name: &str,
    scan: &Scan,
    pixi_executable: &std::path::Path,
) -> miette::Result<Plan> {
    let (graph, mut roots) = selected(workspace, state, defaults, name, scan, pixi_executable)?;
    if roots.is_empty() && scan.prune {
        miette::bail!(
            "native --only cannot express an empty pruned selection; an upstream empty-roots control is needed"
        );
    }
    let allowed = graph.closure(&roots, &Selection::new(), &Selection::new())?;
    let only: Selection = scan
        .values("only")
        .into_iter()
        .map(|n| n.to_ascii_lowercase())
        .collect();
    if !only.is_empty() {
        if !only.is_subset(&allowed) {
            miette::bail!("--only must stay within the saved selection's dependency closure");
        }
        roots = only;
    }
    // Native `--only <pypi package>` installs `python` itself but not python's
    // own dependencies (checked on Pixi 0.85/0.86). Naming python as a root
    // makes native Pixi install that closure too, as `subset list` shows it.
    if graph.packages.contains_key("python") && roots.iter().any(|root| graph.is_pypi(root)) {
        roots.insert("python".into());
    }
    let prefix = workspace.environment(name)?.prefix()?.to_path_buf();
    if workspace
        .environment(name)?
        .selected_platform
        .as_ref()
        .is_some_and(|p| {
            scan.value("platform")
                .is_some_and(|requested| requested != p.name && requested != p.subdir)
        })
        && prefix.is_dir()
        && std::fs::read_dir(&prefix)
            .into_diagnostic()?
            .next()
            .is_some()
    {
        miette::bail!(
            "refusing to switch the platform of a populated prefix: native Pixi may replace that prefix, violating retention of unmanaged files"
        );
    }
    Ok(Plan {
        name: name.into(),
        prefix,
        roots,
    })
}

/// Private Pixi marker of an up-to-date prefix. This is the only prefix file the
/// wrapper ever deletes; Pixi recreates it and merely revalidates without it.
pub const FINGERPRINT: &str = "conda-meta/.pixi-environment-fingerprint";

pub fn forget_fingerprint(prefix: &std::path::Path) -> miette::Result<()> {
    let path = prefix.join(FINGERPRINT);
    match std::fs::remove_file(&path) {
        Ok(()) => {
            if pixi::tracing() {
                eprintln!("pixi-subset: removed {}", path.display());
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(|| format!("removing {}", path.display())),
    }
}

pub fn lock_policy(scan: &Scan, args: &mut Vec<OsString>) {
    if !scan.has("locked")
        && !scan.has("frozen")
        && !crate::env_flag("PIXI_LOCKED")
        && !crate::env_flag("PIXI_FROZEN")
    {
        args.push("--frozen".into());
    }
}

pub fn validate_locked(
    invocation: &Invocation,
    scan: &Scan,
    workspace: &Workspace,
    name: &str,
) -> miette::Result<()> {
    if scan.has("locked") || crate::env_flag("PIXI_LOCKED") {
        let list = pixi::help(&invocation.pixi, "list")?;
        let mut args = scan.project(
            &list,
            &[
                "environment",
                "manifest-path",
                "workspace",
                "json",
                "fields",
                "explicit",
                "sort-by",
                "no-install",
                "frozen",
                "locked",
            ],
        );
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
            "--locked".into(),
            "--no-install".into(),
            "--json".into(),
        ]);
        pixi::capture(pixi::child(&invocation.pixi, "list", &args))?;
    }
    Ok(())
}

pub fn materialize(
    invocation: &Invocation,
    scan: &Scan,
    workspace: &Workspace,
    state: &State,
    defaults: &State,
) -> miette::Result<()> {
    if invocation.verb == "install" && scan.has("all") && scan.has("environment") {
        miette::bail!("--all conflicts with --environment");
    }
    if scan.has("locked") && scan.has("frozen") {
        miette::bail!("--locked conflicts with --frozen");
    }
    if invocation.verb == "run" {
        let mut args = vec!["--dry-run".into(), "--no-install".into()];
        lock_policy(scan, &mut args);
        args.extend(scan.without(&["dry-run", "no-install", "as-is"]));
        // Validate native arguments/task resolution before materialization. A dry
        // run with installation disabled cannot start the requested command.
        let mut dry_run = pixi::child(&invocation.pixi, "run", &args);
        pixi::trace(&dry_run);
        let output = dry_run.output().into_diagnostic()?;
        if !output.status.success() {
            use std::io::Write;
            std::io::stdout()
                .write_all(&output.stdout)
                .into_diagnostic()?;
            std::io::stderr()
                .write_all(&output.stderr)
                .into_diagnostic()?;
            pixi::exit_status(output.status);
        }
    }
    let install_help = pixi::help(&invocation.pixi, "install")?;
    if !install_help.supports("only") {
        miette::bail!("installed Pixi lacks install --only");
    }
    if scan.prune && !install_help.supports("prune") {
        miette::bail!(
            "subset --prune requires a native install --prune option; Pixi 0.85/0.86 --only retains other locked packages and cannot perform exact pruning. No installation was attempted"
        );
    }
    let mut name = environment_name(scan, workspace);
    let environments = if invocation.verb == "install" && scan.has("all") {
        workspace
            .environments_info
            .iter()
            .filter(|e| scan.has("platform") || e.selected_platform.is_some())
            .map(|e| e.name.clone())
            .collect()
    } else if invocation.verb == "install" && scan.has("environment") {
        scan.values("environment").into_iter().collect()
    } else if invocation.verb == "run" {
        task_environments(invocation, scan, workspace, &mut name)?
    } else {
        Selection::from([name.clone()])
    };
    // Preflight every reached environment before modifying any prefix.
    let plans: Vec<_> = environments
        .iter()
        .map(|name| make_plan(workspace, state, defaults, name, scan, &invocation.pixi))
        .collect::<miette::Result<_>>()?;
    for plan in &plans {
        if plan.roots.is_empty() {
            if scan.prune {
                miette::bail!(
                    "native --only cannot express an empty pruned selection; an upstream empty-roots control is needed"
                );
            }
            validate_locked(invocation, scan, workspace, &plan.name)?;
        } else {
            let native_args = if invocation.verb == "install" {
                scan.without(&[
                    "environment",
                    "all",
                    "manifest-path",
                    "workspace",
                    "only",
                    "no-prune",
                    "prune",
                ])
            } else {
                scan.project(
                    &install_help,
                    &[
                        "environment",
                        "all",
                        "manifest-path",
                        "workspace",
                        "only",
                        "no-prune",
                        "prune",
                    ],
                )
            };
            let mut args = Vec::new();
            lock_policy(scan, &mut args);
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
                plan.name.clone().into(),
            ]);
            for root in &plan.roots {
                args.extend(["--only".into(), root.into()]);
            }
            if scan.prune {
                args.push("--prune".into());
            } else if install_help.supports("no-prune") {
                args.push("--no-prune".into());
            }
            args.extend(native_args);
            // Workaround for prefix-dev/pixi#7561: the fingerprint describes the
            // full lock, so native install would skip a changed --only selection.
            // Drop it again afterwards so the partial prefix is never recorded as
            // a complete environment for ordinary `pixi install`.
            forget_fingerprint(&plan.prefix)?;
            let status = pixi::status(pixi::child(&invocation.pixi, "install", &args));
            forget_fingerprint(&plan.prefix)?;
            let status = status?;
            if !status.success() {
                pixi::exit_status(status);
            }
        }
    }
    if invocation.verb == "install" {
        return Ok(());
    }
    let mut args = vec!["--no-install".into()];
    lock_policy(scan, &mut args);
    // Keep an inferred task environment stable between planning and execution.
    if !scan.has("environment") {
        args.extend(["--environment".into(), name.into()]);
    }
    args.extend(scan.args.iter().cloned());
    pixi::run(pixi::child(&invocation.pixi, &invocation.verb, &args))
}

fn task_environments(
    invocation: &Invocation,
    scan: &Scan,
    workspace: &Workspace,
    name: &mut String,
) -> miette::Result<Selection> {
    let task = scan.positionals.first().unwrap().to_string_lossy();
    if scan.has("executable") {
        return Ok(Selection::from([name.clone()]));
    }
    if !workspace
        .environment(name)?
        .tasks
        .iter()
        .any(|t| t == task.as_ref())
        && !scan.has("environment")
    {
        let candidates: Vec<_> = workspace
            .environments_info
            .iter()
            .filter(|e| e.tasks.iter().any(|t| t == task.as_ref()))
            .collect();
        if candidates.len() > 1 {
            miette::bail!("task {task} is ambiguous; specify --environment before materialization");
        }
        if let Some(env) = candidates.first() {
            *name = env.name.clone();
        }
    }
    if !workspace
        .environment(name)?
        .tasks
        .iter()
        .any(|t| t == task.as_ref())
    {
        return Ok(Selection::from([name.clone()]));
    }
    if scan.has("platform") {
        miette::bail!(
            "native task list does not export a resolved plan for an explicit platform; use --executable, or materialize environments separately and run --no-install"
        );
    }
    let mut command = pixi::child(&invocation.pixi, "task", &["list".into(), "--json".into()]);
    command.args([
        OsString::from("--manifest-path"),
        workspace
            .project_info
            .as_ref()
            .unwrap()
            .manifest_path
            .as_os_str()
            .to_os_string(),
    ]);
    let exported: Vec<Value> =
        serde_json::from_slice(&pixi::capture(command)?).into_diagnostic()?;
    let mut tasks = BTreeMap::<(String, String), Value>::new();
    for env in exported {
        let environment = env["environment"]
            .as_str()
            .ok_or_else(|| miette::miette!("native task export omitted environment"))?;
        let mut resolved = BTreeMap::<String, Value>::new();
        for feature in env["features"].as_array().into_iter().flatten() {
            for task in feature["tasks"].as_array().into_iter().flatten() {
                let task_name = task["name"].as_str().unwrap_or_default().to_string();
                if resolved
                    .get(&task_name)
                    .is_some_and(|existing| existing != task)
                {
                    miette::bail!(
                        "ambiguous feature task {task_name}; a native resolved task-plan export is required"
                    );
                }
                resolved.insert(task_name, task.clone());
            }
        }
        for task in env["tasks"].as_array().into_iter().flatten() {
            resolved.insert(
                task["name"].as_str().unwrap_or_default().to_string(),
                task.clone(),
            );
        }
        tasks.extend(
            resolved
                .into_iter()
                .map(|(task, value)| ((environment.to_string(), task), value)),
        );
    }
    let mut environments = Selection::new();
    let mut pending = vec![(name.clone(), task.into_owned())];
    let mut seen = BTreeSet::new();
    while let Some((environment, task)) = pending.pop() {
        if !seen.insert((environment.clone(), task.clone())) {
            continue;
        }
        environments.insert(environment.clone());
        let definition = tasks
            .get(&(environment.clone(), task.clone()))
            .ok_or_else(|| miette::miette!("cannot plan native task {environment}:{task}"))?;
        if definition["default_environment"]
            .as_str()
            .is_some_and(|value| value != environment)
        {
            miette::bail!(
                "task {task} uses default_environment; a native resolved task-plan export is required"
            );
        }
        if scan.has("skip-deps") {
            continue;
        }
        for dependency in definition["depends_on"].as_array().into_iter().flatten() {
            let next = dependency["task_name"]
                .as_str()
                .ok_or_else(|| miette::miette!("unsupported native task dependency export"))?;
            if next.contains("{{") {
                miette::bail!(
                    "templated task dependencies need a native resolved task-plan export"
                );
            }
            pending.push((
                dependency["environment"]
                    .as_str()
                    .unwrap_or(&environment)
                    .to_string(),
                next.to_string(),
            ));
        }
    }
    Ok(environments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_fingerprint_is_removed_from_the_prefix() {
        let dir = tempfile::tempdir().unwrap();
        // A prefix that does not exist yet is not an error.
        forget_fingerprint(&dir.path().join("missing")).unwrap();
        let meta = dir.path().join("conda-meta");
        std::fs::create_dir_all(&meta).unwrap();
        for name in [
            ".pixi-environment-fingerprint",
            "pixi",
            "history",
            "tzdata-1-0.json",
        ] {
            std::fs::write(meta.join(name), "x").unwrap();
        }
        forget_fingerprint(dir.path()).unwrap();
        forget_fingerprint(dir.path()).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&meta)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["history", "pixi", "tzdata-1-0.json"]);
    }
}
