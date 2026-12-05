// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
mod cli;
mod install;
mod state;
mod views;

use clap::{ArgMatches, FromArgMatches};
use miette::{Context, IntoDiagnostic};
use pixi_core::{
    Workspace,
    workspace::{DiscoveryStart, WorkspaceLocator},
};
use pixi_manifest::{FeaturesExt, HasWorkspaceManifest, PixiPlatformName};
use serde::Serialize;
use state::{Selection, State};
use std::{
    fs,
    fs::OpenOptions,
    io::IsTerminal,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

fn platform<'a>(
    environment: &pixi_core::workspace::Environment<'a>,
    target: Option<&PixiPlatformName>,
) -> Option<&'a pixi_manifest::PixiPlatform> {
    target
        .and_then(|name| {
            environment
                .workspace_manifest()
                .workspace
                .platform_by_name(name)
        })
        .or_else(|| environment.installed_resolved_platform())
        .or_else(|| environment.best_declared_platform())
}

fn declared_packages(
    environment: &pixi_core::workspace::Environment<'_>,
    target: Option<&PixiPlatformName>,
) -> Selection {
    let platform = platform(environment, target);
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

fn task_environments(
    workspace: &Workspace,
    environment: &str,
    args: &pixi_cli::run::Args,
    target: Option<&PixiPlatformName>,
) -> miette::Result<Selection> {
    let mut environments = Selection::from([environment.to_string()]);
    if args.executable || args.task.is_empty() {
        return Ok(environments);
    }
    let mut pending = vec![(environment.to_string(), args.task[0].clone())];
    let mut visited = std::collections::BTreeSet::new();
    while let Some((env_name, task_name)) = pending.pop() {
        if !visited.insert((env_name.clone(), task_name.clone())) {
            continue;
        }
        let env = workspace.environment_from_name_or_env_var(Some(env_name.clone()))?;
        let Ok(task) = env.task(&task_name.into(), platform(&env, target)) else {
            continue;
        };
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

fn child(
    pixi: &Path,
    verb: &str,
    matches: &ArgMatches,
    manifest: &Path,
    name: &str,
    excluded: &[&str],
) -> Command {
    let mut command = Command::new(pixi);
    command
        .arg(verb)
        .arg("--manifest-path")
        .arg(manifest)
        .arg("--environment")
        .arg(name);
    let mut excluded = excluded.to_vec();
    excluded.extend(["manifest_path", "workspace", "environment"]);
    command.args(cli::forward(verb, matches, &excluded));
    command
}

fn exit_status(status: ExitStatus) -> ! {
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

fn run_child(mut command: Command) -> miette::Result<()> {
    tracing::debug!(?command, "running Pixi");
    let status = command
        .status()
        .into_diagnostic()
        .wrap_err("starting Pixi")?;
    exit_status(status)
}
fn normalize_python_name(name: &str) -> String {
    regex::Regex::new("[-_.]+")
        .expect("constant regex")
        .replace_all(&name.to_ascii_lowercase(), "-")
        .into_owned()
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

#[tokio::main]
async fn main() -> miette::Result<()> {
    let matches = cli::command().get_matches();
    let (verb, args) = matches.subcommand().expect("required subcommand");
    let verbose = args
        .try_get_one::<u8>("verbose")
        .ok()
        .flatten()
        .copied()
        .unwrap_or(0);
    let quiet = args
        .try_get_one::<u8>("quiet")
        .ok()
        .flatten()
        .copied()
        .unwrap_or(0);
    let level = if quiet > 0 {
        tracing::level_filters::LevelFilter::OFF
    } else {
        match verbose {
            0 => tracing::level_filters::LevelFilter::ERROR,
            1 => tracing::level_filters::LevelFilter::WARN,
            2 => tracing::level_filters::LevelFilter::INFO,
            3 => tracing::level_filters::LevelFilter::DEBUG,
            _ => tracing::level_filters::LevelFilter::TRACE,
        }
    };
    let color = if std::env::var_os("FORCE_COLOR").is_some() {
        "always".into()
    } else if std::env::var_os("NO_COLOR").is_some() {
        "never".into()
    } else {
        cli::value(args, "color").unwrap_or_else(|| "auto".into())
    };
    if color != "auto" {
        console::set_colors_enabled(color == "always");
        console::set_colors_enabled_stderr(color == "always");
    }
    let use_colors = console::colors_enabled_stderr();
    miette::set_hook(Box::new(move |_| {
        Box::new(
            miette::MietteHandlerOpts::default()
                .color(use_colors)
                .build(),
        )
    }))?;
    if cli::flag(args, "no_progress") || !std::io::stderr().is_terminal() {
        pixi_progress::global_multi_progress()
            .set_draw_target(indicatif::ProgressDrawTarget::hidden());
    }
    tracing_subscriber::FmtSubscriber::builder()
        .with_max_level(level)
        .with_ansi(use_colors)
        .with_writer(std::io::stderr)
        .init();
    let pixi = PathBuf::from(
        cli::values(args, "pixi")
            .first()
            .cloned()
            .unwrap_or_else(|| "pixi".into()),
    );
    let wrapped = cli::WRAPPED.contains(&verb);
    // Script commands own their environment and lock policy, independently of
    // any checkout's subset. Forward their complete native invocation unchanged.
    if wrapped && cli::value(args, "script").is_some() {
        let mut command = Command::new(&pixi);
        command.arg(verb).args(cli::forward(verb, args, &[]));
        return run_child(command);
    }
    if cli::flag(args, "no_lock_file_update") {
        miette::bail!("--no-lock-file-update is deprecated; use --frozen and --no-install");
    }
    let start = if let Some(path) = cli::values(args, "manifest_path").first() {
        DiscoveryStart::ExplicitManifest(PathBuf::from(path))
    } else if let Some(name) = cli::value(args, "workspace") {
        DiscoveryStart::WorkspaceRegistry(name)
    } else {
        DiscoveryStart::CurrentDir
    };
    let mut locator = WorkspaceLocator::for_cli().with_search_start(start);
    if wrapped {
        let source = pixi_config::ConfigSourceCli::from_arg_matches(args).into_diagnostic()?;
        locator = locator.with_global_config_source(source.source());
        if ["install", "run", "shell", "shell-hook"].contains(&verb) {
            locator = locator
                .with_cli_config(pixi_config::ConfigCli::from_arg_matches(args).into_diagnostic()?);
        }
    }
    let workspace = locator.locate().await?;
    let target = cli::value(args, "platform")
        .map(|name| name.parse::<PixiPlatformName>().into_diagnostic())
        .transpose()?;
    let target = target
        .map(|name| {
            pixi_api::workspace::platforms::resolve_platforms(
                &(&workspace).workspace_manifest().workspace.platforms,
                &[name],
            )
            .map(|platforms| platforms[0].name().clone())
        })
        .transpose()?;
    let requested_envs: Vec<_> = cli::values(args, "environment")
        .iter()
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    let environment =
        workspace.environment_from_name_or_env_var(requested_envs.first().cloned())?;
    let name = environment.name().as_str();
    let declared = declared_packages(&environment, target.as_ref());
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
    let defaults = State::load(&workspace.root().join("pixi-subset.toml"))?;
    let selection = |state: &State, env_name: &str, declared: &Selection| {
        state::canonical(
            &state.selection(env_name, &defaults.selection(env_name, declared)),
            declared,
        )
    };
    let mut selected = selection(&state, name, &declared);
    match verb {
        "include" | "exclude" => {
            let requested = state::canonical(
                &cli::values(args, "packages")
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                &declared,
            );
            if verb == "include" {
                if cli::flag(args, "all") {
                    selected = declared;
                } else {
                    state::validate(&requested, &declared)?;
                    selected.extend(requested);
                }
            } else if cli::flag(args, "all") {
                selected.clear();
            } else {
                selected.retain(|name| !requested.contains(name));
            }
            state
                .environments
                .insert(name.into(), state::Environment { packages: selected });
            state.save(&state_path)?;
            return Ok(());
        }
        "reset" => {
            state.environments.remove(name);
            state.save(&state_path)?;
            return Ok(());
        }
        "show" => {
            if cli::flag(args, "json") {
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
        _ => {}
    }
    let lock_usage = if cli::flag(args, "locked") && !cli::flag(args, "as_is") {
        pixi_core::environment::LockFileUsage::Locked
    } else {
        pixi_core::environment::LockFileUsage::Frozen
    };
    // Check the full resolution before looking at a narrowed installation view.
    if lock_usage == pixi_core::environment::LockFileUsage::Locked {
        workspace
            .update_lock_file(
                None,
                pixi_core::UpdateLockFileOptions {
                    lock_file_usage: lock_usage,
                    no_install: true,
                    ..Default::default()
                },
            )
            .await?;
    }
    if verb == "list" {
        return views::list(
            &pixi,
            args,
            &workspace.workspace.provenance.path,
            name,
            &environment.dir(),
            &declared,
        );
    }
    state::validate(&selected, &declared)?;
    if verb == "tree" {
        return views::tree(&pixi, args, &workspace, name, &selected, target.as_ref());
    }
    let run_args = if verb == "run" {
        Some(pixi_cli::run::Args::from_arg_matches(args).into_diagnostic()?)
    } else {
        None
    };
    let no_install = cli::flag(args, "no_install")
        || cli::flag(args, "as_is")
        || run_args
            .as_ref()
            .is_some_and(|run| run.dry_run || run.task.is_empty());
    if !no_install {
        let environments: Selection = if verb == "install" && cli::flag(args, "all") {
            workspace
                .environments()
                .iter()
                .map(|env| env.name().to_string())
                .collect()
        } else if verb == "install" && !requested_envs.is_empty() {
            requested_envs.into_iter().collect()
        } else if let Some(run) = &run_args {
            task_environments(&workspace, name, run, target.as_ref())?
        } else {
            Selection::from([name.to_string()])
        };
        let options = install::Options {
            prune: cli::flag(args, "prune"),
            platform: target.clone(),
            lock_usage,
            only: cli::values(args, "only")
                .iter()
                .map(|v| v.to_string_lossy().into_owned())
                .collect(),
            skip: cli::values(args, "skip")
                .iter()
                .map(|v| v.to_string_lossy().into_owned())
                .collect(),
            skip_with_deps: cli::values(args, "skip_with_deps")
                .iter()
                .map(|v| v.to_string_lossy().into_owned())
                .collect(),
        };
        for env_name in environments {
            let env = workspace.environment_from_name_or_env_var(Some(env_name.clone()))?;
            // Native install --all skips incompatible environments on this host.
            if verb == "install"
                && cli::flag(args, "all")
                && target.is_none()
                && env.best_declared_platform().is_none()
            {
                continue;
            }
            let declared = declared_packages(&env, target.as_ref());
            let roots = selection(&state, &env_name, &declared);
            state::validate(&roots, &declared)?;
            install::install(&workspace, &env_name, &roots, &options).await?;
        }
    }
    drop(guard);
    if verb == "install" {
        return Ok(());
    }
    // Place the installation guard before the run command's -- boundary.
    let command = {
        let mut command = Command::new(&pixi);
        command
            .arg(verb)
            .arg("--as-is")
            .arg("--manifest-path")
            .arg(&workspace.workspace.provenance.path)
            .arg("--environment")
            .arg(name)
            .args(cli::forward(
                verb,
                args,
                &["manifest_path", "workspace", "environment", "as_is"],
            ));
        command
    };
    run_child(command)
}
