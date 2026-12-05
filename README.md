# pixi-subset

Work with a persistent selection of packages from a Pixi workspace, using the
same environment prefix as ordinary Pixi commands.

## Install

Requires Rust 1.100 or newer and Pixi **0.86** or newer.

```sh
cargo install --path . --locked
pixi subset --help
```

Alternatively, build and install through Pixi, choosing the executable name:

```sh
pixi run install-as pixi-subset
pixi run install-as pixi-subset --dest /path/to/bin
```

The default destination is `$PIXI_HOME/bin`, or `~/.pixi/bin` when PIXI_HOME is
unset. Keep a binary named `pixi-subset` on PATH to use `pixi subset`. A different
name, such as `pixi-subset-dev`, is useful for testing alongside a regular build.
`pixi run install-debug-as NAME` installs a debug build.

## Choose packages and start working

```sh
pixi lock
pixi subset exclude --all
pixi subset include yarp idyntree pinocchio
pixi subset shell
```

Selection commands do not install anything. `install`, `run`, `shell`, and
`shell-hook` materialize the selected packages and their transitive dependencies.
They use the existing full lockfile without changing it. `--locked` checks that
it is current; `--frozen` is the default policy.

```sh
pixi subset include pytorch
pixi subset run python my_script.py
pixi subset exclude pytorch
pixi subset install          # keep packages already installed
pixi subset install --prune  # remove packages no longer needed by the subset
```

Excluding a package removes it from the explicit selection. It can still be
installed if another selected package needs it. `--prune` also works with
`run`, `shell`, and `shell-hook`; it preserves files built independently on top
of the environment.

## Commands

| Command | Purpose |
| --- | --- |
| `include <PACKAGES>` / `include --all` | Include named packages or snapshot all currently declared packages. |
| `exclude <PACKAGES>` / `exclude --all` | Remove explicit selections or select nothing. |
| `reset` | Return to the workspace's default selection. |
| `show [--json]` | Show explicitly selected packages. |
| `install [--prune]` | Install the subset and its dependencies. |
| `run [--prune] <COMMAND>...` | Run a task or command after installing the subset. |
| `shell [--prune]` | Start a shell after installing the subset. |
| `shell-hook [--prune] [-s SHELL \| --json]` | Print the subset's activation script or environment variables. |
| `list [OPTIONS] [REGEX]` | Show packages actually installed, including retained packages outside the selection. |
| `tree [OPTIONS] [REGEX]` | Show the selected packages' locked dependency trees. |

Wrapped commands accept the options, aliases and validation of **Pixi 0.86**.
Use `-e/--environment` for a named environment, `-m/--manifest-path` for a
workspace directory or manifest, and `-w/--workspace` for a registered workspace.
Install also accepts repeated `-e`, `--all`, `--platform`, `--only`, `--skip`,
and `--skip-with-deps`. Temporary filters do not change your saved selection;
`--only` must stay within its dependency closure.

```sh
pixi subset run --no-install --clean-env python my_script.py
pixi subset install -e default -e dev --offline
pixi subset list --fields name,version --sort-by kind '^python'
pixi subset tree --invert --json math
pixi subset shell-hook --shell bash --no-completions
```

`--no-install`, `--as-is`, and `run --dry-run` skip materialization. A bare
`run` lists available tasks. Arguments after a run command are passed to it
unchanged, including option-looking arguments. Logging, configuration,
activation, prompt, color and progress options are forwarded as well.

Script invocations (`--script`, including experimental script modes) are
forwarded to Pixi unchanged. They use their own script environments and lock
policy, independently of the current checkout's subset selection.

See the [command compatibility notes](docs/cli-compatibility.md) for scope and
output details. List text output is tab-separated; list JSON contains native
metadata where available, supplemented by actual installed inventory. Tree
output is restricted to the selected dependency graph, including inverted trees.

## Workspace defaults

Optionally commit a `pixi-subset.toml` next to the workspace manifest:

```toml
version = 1

[environments.default]
packages = ["yarp", "idyntree", "pinocchio"]

[environments.dev]
packages = ["planner", "perception"]
```

Without a configured default, the initial selection is all declared packages.
Use `exclude --all` before `include` to start from an empty selection.

Your overrides are saved per environment in `.pixi/subset.toml` and should stay
out of version control with the rest of `.pixi`. `reset` removes your override.
`include --all` captures today's declared packages; it does not automatically
select packages added later. If a selected package disappears from the manifest,
exclude it or reset before installing again.

## Ordinary Pixi commands

`pixi install`, `pixi run`, and `pixi shell` keep their usual full-environment
behavior and use the same prefix. Use `pixi subset run` for subsequent
subset-aware commands, including inside a subset shell.

Binary conda packages, Pixi source packages, and PyPI packages use Pixi's
installer. PyPI conditional filtering follows Pixi 0.86 and may retain extra
conditional dependencies. Avoid simultaneously synchronizing the same prefix
with ordinary Pixi and subset commands.

## Development environment

The dependency constraints in `pixi.toml` use lower bounds. `pixi.lock` records
exact versions for reproducible builds. `pkgconf`, Rust, Python and the Linux C
compiler are provided by the Pixi environment; CI caches and reuses them.

## License

Copyright (c) 2026 Generative Bionics S.R.L. Licensed under BSD-3-Clause.
Third-party notices are retained in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

[Related Pixi proposal](https://github.com/prefix-dev/pixi/issues/7118).
