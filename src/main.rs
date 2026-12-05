// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause

mod install;
mod state;

use clap::{Args, Parser, Subcommand};
use clap_verbosity_flag::Verbosity;
use miette::{Context, IntoDiagnostic};
use pixi_core::workspace::{DiscoveryStart, WorkspaceLocator};
use pixi_manifest::FeaturesExt;
use serde::Serialize;
use state::{Selection, State};

fn normalize_python_name(name: &str) -> String {
    regex::Regex::new("[-_.]+")
        .expect("constant regex")
        .replace_all(&name.to_ascii_lowercase(), "-")
        .into_owned()
}

fn declared_packages(environment: &pixi_core::workspace::Environment<'_>) -> Selection {
    let platform = environment.installed_or_best_declared_platform();
    environment
        .combined_dependencies(platform)
        .names()
        .map(|n| n.as_normalized().to_string())
        .chain(
            environment
                .pypi_dependencies(platform)
                .names()
                .map(|n| n.as_normalized().to_string()),
        )
        .collect()
}

/// Follow only the requested task graph, including explicitly named dependency
/// environments, before invoking Pixi with --as-is for the whole task graph.
fn task_environments(
    workspace: &pixi_core::Workspace,
    environment: &str,
    args: &Run,
) -> miette::Result<Selection> {
    let mut environments = Selection::from([environment.to_string()]);
    if args.executable {
        return Ok(environments);
    }
    let mut pending = vec![(environment.to_string(), args.command[0].clone())];
    let mut visited = std::collections::BTreeSet::new();
    while let Some((env_name, task_name)) = pending.pop() {
        if !visited.insert((env_name.clone(), task_name.clone())) {
            continue;
        }
        let env = workspace.environment_from_name_or_env_var(Some(env_name.clone()))?;
        let Ok(task) = env.task(&task_name.into(), env.installed_or_best_declared_platform())
        else {
            continue;
        };
        if let Some(target) = task.default_environment() {
            environments.insert(target.to_string());
        }
        if !args.skip_deps {
            for dependency in task.depends_on() {
                let target = dependency
                    .environment
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| env_name.clone());
                environments.insert(target.clone());
                pending.push((target, dependency.task_name.to_string()));
            }
        }
    }
    Ok(environments)
}
use std::{
    fs,
    fs::OpenOptions,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

/* -------------------------------------------- CLI -------------------------------------------- */

/// Persistent checkout-local installation subsets for Pixi.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// Path to pixi.toml, pyproject.toml or a workspace directory.
    #[arg(long, short = 'm', global = true)]
    manifest_path: Option<PathBuf>,
    /// Named environment (defaults to PIXI_ENVIRONMENT_NAME, then default).
    #[arg(long, short = 'e', global = true)]
    environment: Option<String>,
    /// Pixi executable for activation, task execution and tree rendering.
    #[arg(long, default_value = "pixi", global = true)]
    pixi: PathBuf,
    #[command(flatten)]
    verbose: Verbosity,
    #[command(subcommand)]
    command: SubsetCommand,
}

#[derive(Debug, Subcommand)]
enum SubsetCommand {
    /// Add dependency roots without installing anything.
    Include(Packages),
    /// Remove explicit roots; transitive dependencies can still be installed.
    Exclude(Packages),
    /// Remove this environment's local override and use workspace defaults.
    Reset,
    /// Show explicitly selected roots without installing anything.
    Show(Output),
    /// Install the selected closure, optionally pruning the shared prefix.
    Install(Materialize),
    /// Install the subset, then run a Pixi task or command.
    Run(Run),
    /// Install the subset, then start a Pixi shell.
    Shell(Materialize),
    /// Install the subset, then print its activation script.
    ShellHook(Hook),
    /// List packages actually installed in the shared prefix.
    List(Output),
    /// Show selected roots and their locked dependency trees.
    Tree,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Packages {
    /// Package names declared in this environment.
    #[arg(num_args = 1..)]
    packages: Vec<String>,
    /// Snapshot all declared roots, or empty the selection.
    #[arg(long)]
    all: bool,
}

#[derive(Debug, Args)]
struct Materialize {
    /// Remove installed packages outside the selected dependency closure.
    #[arg(long)]
    prune: bool,
}

#[derive(Debug, Args)]
struct Output {
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct Hook {
    #[command(flatten)]
    materialize: Materialize,
    #[arg(long, short = 's', conflicts_with = "json")]
    shell: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct Run {
    #[command(flatten)]
    materialize: Materialize,
    #[arg(long, short = 'x')]
    executable: bool,
    #[arg(long)]
    clean_env: bool,
    #[arg(long)]
    skip_deps: bool,
    #[arg(long)]
    templated: bool,
    #[arg(long, short = 'n')]
    dry_run: bool,
    /// Task/command and arguments; use -- before option-like commands.
    #[arg(required = true, trailing_var_arg = true)]
    command: Vec<String>,
}

fn pixi_command(cli: &Cli, manifest: &Path, environment: &str, operation: &str) -> Command {
    let mut command = Command::new(&cli.pixi);
    command
        .arg(operation)
        .arg("--manifest-path")
        .arg(manifest)
        .arg("--environment")
        .arg(environment);
    command
}

fn run_child(mut command: Command) -> miette::Result<ExitStatus> {
    tracing::debug!(?command, "running Pixi");
    command.status().into_diagnostic().wrap_err("starting Pixi")
}

#[derive(Debug, Serialize)]
struct Installed {
    name: String,
    version: String,
    kind: &'static str,
}

fn entries(path: &Path) -> miette::Result<Vec<PathBuf>> {
    match fs::read_dir(path) {
        Ok(entries) => entries
            .map(|entry| entry.map(|e| e.path()).into_diagnostic())
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).into_diagnostic(),
    }
}

/// Installed metadata is authoritative; the lock file also contains packages
/// which may never have been materialized.
fn installed(prefix: &Path) -> miette::Result<Vec<Installed>> {
    let mut packages = Vec::new();
    for path in entries(&prefix.join("conda-meta"))? {
        if path.extension().is_some_and(|ext| ext == "json") {
            let record: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&path).into_diagnostic()?)
                    .into_diagnostic()?;
            if let (Some(name), Some(version)) =
                (record["name"].as_str(), record["version"].as_str())
            {
                packages.push(Installed {
                    name: name.into(),
                    version: version.into(),
                    kind: "conda",
                });
            }
        }
    }
    let mut sites = vec![prefix.join("Lib/site-packages")];
    for path in entries(&prefix.join("lib"))? {
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("python"))
        {
            sites.push(path.join("site-packages"));
        }
    }
    for site in sites {
        for path in entries(&site)? {
            if !path.extension().is_some_and(|ext| ext == "dist-info") {
                continue;
            }
            if fs::read_to_string(path.join("INSTALLER"))
                .unwrap_or_default()
                .trim()
                == "conda"
            {
                continue;
            }
            let metadata = fs::read_to_string(path.join("METADATA")).into_diagnostic()?;
            let field = |name: &str| {
                metadata
                    .lines()
                    .find_map(|line| line.strip_prefix(name))
                    .map(str::trim)
                    .map(String::from)
            };
            if let (Some(name), Some(version)) = (field("Name:"), field("Version:"))
                && !packages
                    .iter()
                    .any(|p| normalize_python_name(&p.name) == normalize_python_name(&name))
            {
                packages.push(Installed {
                    name,
                    version,
                    kind: "pypi",
                });
            }
        }
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name).then(a.kind.cmp(b.kind)));
    Ok(packages)
}

/* -------------------------------------------- MAIN ------------------------------------------- */

#[tokio::main]
async fn main() -> miette::Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::FmtSubscriber::builder()
        .with_max_level(cli.verbose)
        .with_writer(std::io::stderr)
        .init();
    let start = cli
        .manifest_path
        .clone()
        .map(DiscoveryStart::ExplicitManifest)
        .unwrap_or(DiscoveryStart::CurrentDir);
    let workspace = WorkspaceLocator::for_cli()
        .with_search_start(start)
        .locate()
        .await?;
    let environment = workspace.environment_from_name_or_env_var(cli.environment.clone())?;
    let name = environment.name().as_str();
    let declared = declared_packages(&environment);
    let root = workspace.root();
    let state_path = workspace.pixi_dir().join("subset.toml");
    fs::create_dir_all(workspace.pixi_dir()).into_diagnostic()?;
    let guard = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(workspace.pixi_dir().join("subset.lock"))
        .into_diagnostic()?;
    fs2::FileExt::lock_exclusive(&guard).into_diagnostic()?;
    let mut state = State::load(&state_path)?;
    let defaults = State::load(&root.join("pixi-subset.toml"))?;
    let fallback = state::canonical(&defaults.selection(name, &declared), &declared);
    let mut selected = state::canonical(&state.selection(name, &fallback), &declared);

    match &cli.command {
        SubsetCommand::Include(args) => {
            if args.all {
                selected = declared;
            } else {
                let requested =
                    state::canonical(&args.packages.iter().cloned().collect(), &declared);
                state::validate(&requested, &declared)?;
                selected.extend(requested);
            }
            state
                .environments
                .insert(name.into(), state::Environment { packages: selected });
            state.save(&state_path)?;
            return Ok(());
        }
        SubsetCommand::Exclude(args) => {
            if args.all {
                selected.clear();
            } else {
                for package in state::canonical(&args.packages.iter().cloned().collect(), &declared)
                {
                    selected.remove(&package);
                }
            }
            state
                .environments
                .insert(name.into(), state::Environment { packages: selected });
            state.save(&state_path)?;
            return Ok(());
        }
        SubsetCommand::Reset => {
            state.environments.remove(name);
            state.save(&state_path)?;
            return Ok(());
        }
        SubsetCommand::Show(output) => {
            if output.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&selected).into_diagnostic()?
                );
            } else {
                for package in &selected {
                    println!("{package}");
                }
            }
            return Ok(());
        }
        SubsetCommand::List(output) => {
            let packages = installed(&environment.dir())?;
            if output.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&packages).into_diagnostic()?
                );
            } else {
                for p in packages {
                    println!("{}\t{}\t{}", p.name, p.version, p.kind);
                }
            }
            return Ok(());
        }
        _ => state::validate(&selected, &declared)?,
    }

    let manifest = &workspace.workspace.provenance.path;
    if !matches!(cli.command, SubsetCommand::Tree) {
        let prune = match &cli.command {
            SubsetCommand::Install(args) | SubsetCommand::Shell(args) => args.prune,
            SubsetCommand::Run(args) => args.materialize.prune,
            SubsetCommand::ShellHook(args) => args.materialize.prune,
            _ => false,
        };
        let environments = if let SubsetCommand::Run(args) = &cli.command {
            task_environments(&workspace, name, args)?
        } else {
            Selection::from([name.to_string()])
        };
        for environment_name in environments {
            let env = workspace.environment_from_name_or_env_var(Some(environment_name.clone()))?;
            let declared = declared_packages(&env);
            let roots = state::canonical(
                &state.selection(
                    &environment_name,
                    &defaults.selection(&environment_name, &declared),
                ),
                &declared,
            );
            state::validate(&roots, &declared)?;
            install::install(&workspace, &environment_name, &roots, prune).await?;
        }
    }
    // Interactive shells must not hold the state lock for their lifetime.
    drop(guard);
    let status = match &cli.command {
        SubsetCommand::Install(_) => return Ok(()),
        SubsetCommand::Run(args) => {
            let mut command = pixi_command(&cli, manifest, name, "run");
            command.arg("--as-is");
            for (enabled, flag) in [
                (args.executable, "--executable"),
                (args.clean_env, "--clean-env"),
                (args.skip_deps, "--skip-deps"),
                (args.templated, "--templated"),
                (args.dry_run, "--dry-run"),
            ] {
                if enabled {
                    command.arg(flag);
                }
            }
            command.arg("--").args(&args.command);
            run_child(command)?
        }
        SubsetCommand::Shell(_) => {
            let mut command = pixi_command(&cli, manifest, name, "shell");
            command.arg("--as-is");
            run_child(command)?
        }
        SubsetCommand::ShellHook(args) => {
            let mut command = pixi_command(&cli, manifest, name, "shell-hook");
            command.arg("--as-is");
            if let Some(shell) = &args.shell {
                command.arg("--shell").arg(shell);
            }
            if args.json {
                command.arg("--json");
            }
            run_child(command)?
        }
        SubsetCommand::Tree => {
            if selected.is_empty() {
                return Ok(());
            }
            let regex = format!(
                "^({})$",
                selected
                    .iter()
                    .map(|s| regex::escape(s))
                    .collect::<Vec<_>>()
                    .join("|")
            );
            let mut command = pixi_command(&cli, manifest, name, "tree");
            command.arg("--frozen").arg("--no-install").arg(regex);
            run_child(command)?
        }
        _ => unreachable!(),
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        std::process::exit(
            status
                .code()
                .unwrap_or_else(|| 128 + status.signal().unwrap_or(1)),
        );
    }
    #[cfg(not(unix))]
    std::process::exit(status.code().unwrap_or(1));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_arguments_are_exclusive_and_required() {
        for args in [
            vec!["subset", "include"],
            vec!["subset", "include", "--all", "planner"],
            vec!["subset", "exclude"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        assert!(Cli::try_parse_from(["subset", "include", "planner", "perception"]).is_ok());
        assert!(Cli::try_parse_from(["subset", "exclude", "--all"]).is_ok());
    }
    #[test]
    fn command_options_are_not_consumed_by_wrapper() {
        let cli =
            Cli::try_parse_from(["subset", "-e", "dev", "run", "echo", "-e", "hello"]).unwrap();
        let SubsetCommand::Run(args) = cli.command else {
            panic!()
        };
        assert_eq!(args.command, ["echo", "-e", "hello"]);
        assert_eq!(cli.environment.as_deref(), Some("dev"));
    }
}
