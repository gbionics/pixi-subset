# pixi-subset

Keep a checkout-local selection of packages for a Pixi workspace. The extension
is written in Rust and delegates Pixi operations to your installed `pixi`
executable. It does not contain a second Pixi installer.

## Current status

**Pixi 0.86 supports selection management, native help, scripts, and explicit
non-installing passthrough. It cannot yet provide the complete subset execution
semantics through its CLI.** The wrapper reports the missing capabilities and
stops before installation rather than falling back to an embedded installer.

Check your installed Pixi:

```sh
pixi subset doctor
pixi subset doctor --json
```

The required upstream options are **proposals**, not existing Pixi flags. See
[the missing CLI capabilities and reproducible observations](docs/pixi-cli-gaps.md).
An option appearing in help is a capability check; it is not proof that its
behavior satisfies the proposed contract.

## Install

Use Rust 1.100 or newer. Pixi 0.86 is the tested baseline for workspace discovery.

```sh
cargo install --path . --locked
pixi subset --help
```

Or build and install through Pixi, choosing the executable name:

```sh
pixi run install-as pixi-subset
pixi run install-as pixi-subset --dest /path/to/bin
pixi run install-debug-as pixi-subset-dev
```

The default destination is `$PIXI_HOME/bin`, or `~/.pixi/bin` if unset. Keep a
binary named `pixi-subset` on PATH to use `pixi subset`. To choose the underlying
executable, put `--pixi PATH` before the subcommand or set `PIXI_SUBSET_PIXI`.

## Choose packages

```sh
pixi subset exclude --all
pixi subset include yarp idyntree pinocchio
pixi subset show
pixi subset include pytorch
pixi subset exclude pytorch
```

These commands only change your selection. They do not install packages, solve
dependencies, or change the manifest or lockfile. `show` displays explicit roots;
excluding a root does not prohibit its installation as another root's dependency.

| Command | Purpose |
| --- | --- |
| `include <PACKAGES>...` / `include --all` | Include named roots or snapshot currently declared packages. |
| `exclude <PACKAGES>...` / `exclude --all` | Remove explicit roots or select nothing. |
| `reset` | Restore the workspace-defined default selection. |
| `show [--json]` | Display explicitly selected packages. |
| `doctor [--json]` | Check installed Pixi for the proposed native subset capabilities. |

Use `-m/--manifest-path`, `-w/--workspace`, and `-e/--environment` to select a
workspace or environment. Native commands get their options from the installed
executable, so newly added native flags do not require a rebuilt extension.
Put native options after the wrapped subcommand; arguments after a run command
are preserved, including an argument literally named `--prune`.

## Subset operations

The wrapper delegates `install`, `run`, `shell`, `shell-hook`, `list`, and `tree`.
`--help` is the installed command's own help. These subset-aware operations are
**blocked on Pixi 0.86** because the required native controls are absent.

Once an upstream CLI implements the [documented contract](docs/pixi-cli-gaps.md):

```sh
pixi subset install          # retain already installed packages
pixi subset shell
pixi subset run python my_script.py
pixi subset install --prune  # opt into removing packages outside the closure
pixi subset list             # actual installed inventory, including retained packages
pixi subset tree             # selected roots and their dependency graph
```

Selection remains separate from materialization. A temporary effective-selection
file passes each environment's roots to the native command, including an explicit
empty selection. Native Pixi owns source builds, dependency traversal, task
execution, activation and the normal installation prefix.

Explicit non-installing calls already work, subject to the native command's own
requirements. They use the existing prefix; they do not install the saved subset:

```sh
pixi subset run --no-install python my_script.py
pixi subset run --dry-run my-task
pixi subset shell-hook --as-is --shell bash
```

`--prune` conflicts with non-installing calls. Script invocations (`--script`)
are delegated unchanged and use the script's independent environment and lock
policy. Ordinary `pixi install`, `pixi run`, and `pixi shell` retain their full
environment semantics. Frozen is the default policy for workspace operations;
explicit `--locked` / `PIXI_LOCKED` is passed through to Pixi.

## Workspace defaults

Optionally commit `pixi-subset.toml` beside your workspace manifest:

```toml
version = 1

[environments.default]
packages = ["yarp", "idyntree", "pinocchio"]

[environments.dev]
packages = ["planner", "perception"]
```

Without a configured default, select all roots reported by `pixi info --json`.
Use `exclude --all` before `include` to start empty. Overrides are saved per
environment in `.pixi/subset.toml` and stay out of version control with `.pixi`.
`reset` removes your override. `include --all` is a snapshot, not a rule that
includes future dependencies. If a selected root is removed from the workspace,
it remains visible in `show`; exclude it or reset to repair the selection.

## License

Copyright (c) 2026 Generative Bionics S.R.L. BSD-3-Clause.
