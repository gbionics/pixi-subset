# pixi-subset

Choose packages to work with in a Pixi workspace, keeping your selection local
to the checkout and using the normal environment prefix.

Installation always runs your installed **`pixi install --only`**. Published
Rattler crates read the lockfile and installed Conda inventory; no Pixi Rust
crates or separate installer are embedded. Source builds and PyPI installation
stay with Pixi.

## Current limitations

Pixi **0.86** is the tested baseline. Fresh subsets, inventory listing, dependency
trees and selection management work. Its selective installer has limitations:

- Changing `--only` can return success without installing the new selection.
  The wrapper verifies the prefix and stops before starting your command/shell
  when requested packages are missing or have the wrong locked version.
- Packages absent from the current lock can be removed by native installation.
  The wrapper refuses such calls before installation unless native retention
  controls are available. An empty additive selection is a no-op.
- `--prune` requires a native pruning option. Pixi 0.86 lacks it, so pruning is
  explicitly rejected; the wrapper does not delete files itself.

Run `pixi subset doctor [--json]` to inspect native capabilities. The
[upstream gap report](docs/pixi-cli-gaps.md) contains exact observations and a
runnable reproduction. These checks detect limitations; they do not fix Pixi's
installer cache or promise that source builds are fresh.

## Install

Use Rust 1.100 or newer, or build through the supplied Pixi environment:

```sh
cargo install --path . --locked
# Alternatively, choose an executable name and optional destination:
pixi run install-as pixi-subset
pixi run install-as pixi-subset --dest /path/to/bin
pixi run install-debug-as pixi-subset-dev
```

The default destination is `$PIXI_HOME/bin`, or `~/.pixi/bin` if unset. Keep a
binary named `pixi-subset` on PATH to use `pixi subset`. To choose the underlying
executable, put `--pixi PATH` before the subcommand or set `PIXI_SUBSET_PIXI`.

## Choose and install packages

```sh
pixi lock
pixi subset exclude --all
pixi subset include yarp idyntree pinocchio
pixi subset show
pixi subset install
pixi subset shell
```

Selection commands do not install packages, solve dependencies or modify your
manifest/lockfile. Installation includes the packages you explicitly selected
and all the dependencies they need.

For example, if you select `planner` and `perception`, and both require `math`:

- `pixi subset show` lists `planner` and `perception`.
- `pixi subset install` also includes `math` automatically. You do not need to
  select `math` yourself.

Excluding a package only removes it from your explicit selection. It can still
be installed if another selected package needs it. For example, excluding
`planner` still leaves `math` required by `perception`.

Installed packages are retained by default, subject to the checked native limits
above. If a changed selection hits Pixi's cache bug, the operation reports an
error; it does not silently proceed with an incomplete environment.

| Command | Purpose |
| --- | --- |
| `include <PACKAGES>...` / `include --all` | Include named packages or select all currently declared packages. |
| `exclude <PACKAGES>...` / `exclude --all` | Remove packages from your selection or select nothing. |
| `reset` | Restore the workspace-defined default selection. |
| `show [--json]` | Display explicitly selected packages. |
| `install [--prune]` | Delegate selective installation and verify its result. |
| `run <COMMAND>...` | Prepare reached environments, verify, then run with native installation disabled. |
| `shell` / `shell-hook` | Prepare and verify the subset, then delegate activation. |
| `list [OPTIONS] [REGEX]` | List actual installed Conda and Python distribution metadata. |
| `tree [OPTIONS] [REGEX]` | Display the selected dependency graph, including inverted/JSON views. |
| `doctor [--json]` | Explain available native controls and remaining limitations. |

Use `-m/--manifest-path`, `-w/--workspace`, and `-e/--environment` to select a
workspace or environment. Native help comes from the installed executable. Put
native options after the wrapped subcommand. Arguments after a run command are
preserved, including an argument literally named `--prune`.

```sh
pixi subset install -e default -e dev
pixi subset install --only planner --skip optional-package
pixi subset run --no-install --clean-env python my_script.py
pixi subset shell-hook --shell bash --no-completions
pixi subset list --fields name,version --sort-by kind '^python'
pixi subset tree --invert --json math
```

Temporary `--only` selections must be among the packages you selected or their
dependencies. Repeated `-e` and install's `--all` use each environment's own
selection. Static task dependencies across environments are planned using native
JSON; ambiguous,
templated or otherwise unresolvable task plans fail before installation.

`--no-install`, `--as-is`, `run --dry-run` and bare `run` bypass materialization.
`--prune` conflicts with non-installing calls. Scripts (`--script`) are forwarded
unchanged and use their independent environments/lock policy. Frozen is the
default workspace policy; explicit `--locked` / `PIXI_LOCKED` remains native.

List output is tab-separated or JSON, with actual prefix metadata taking priority
over locked versions. Conda-owned Python metadata is not listed twice. Python
metadata is read without executing Python or `.pth` files. PyPI marker/extras
interpretation comes from native `pixi tree --json`.

For source records with no locked version, verification confirms presence only;
for versioned PyPI records it compares distribution versions. Pixi remains
responsible for artifact hashes, source rebuilds and source freshness. See the
[compatibility notes](docs/cli-compatibility.md) for precise verification limits.

## Workspace defaults

Optionally commit `pixi-subset.toml` beside your workspace manifest:

```toml
version = 1

[environments.default]
packages = ["yarp", "idyntree", "pinocchio"]

[environments.dev]
packages = ["planner", "perception"]
```

Without a configured default, select all packages declared for that environment.
Use `exclude --all` before `include` to start empty. Overrides are saved per
environment in `.pixi/subset.toml` and stay out of version control with `.pixi`.
`reset` removes your override. `include --all` is a snapshot, not a rule that
includes future dependencies. Packages removed from the workspace remain visible
in `show`; exclude them or reset to update your selection.

Ordinary `pixi install/run/shell` retain their full-environment semantics. Avoid
simultaneous ordinary Pixi and subset operations on the same prefix; preflight
inventory checks do not constitute a shared transaction with another process.

## License

Copyright (c) 2026 Generative Bionics S.R.L. BSD-3-Clause.
