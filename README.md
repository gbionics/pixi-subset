# pixi-subset

A [Pixi](https://pixi.sh) extension to install and use only a subset of the
packages of an environment.

In a large workspace you often need only some of the packages of an environment.
`pixi install --only` can install them, but the next `pixi run` or `pixi shell`
installs everything again. `pixi subset` remembers your choice instead:

```sh
pixi subset exclude --all            # start from an empty subset
pixi subset insert planner gui      # choose the packages you work with
pixi subset install                 # install them and their dependencies
pixi subset run test                # run and shell keep using the subset
pixi subset shell
```

The lock file still covers the whole workspace. The subset only decides which
of the already locked packages are installed, in the usual environment location.
Plain `pixi install`, `pixi run` and `pixi shell` are unchanged and keep
installing the whole environment.

## The subset of an environment

Each environment has a subset: the packages you selected. Any package of the
environment can be selected, including dependencies that `pixi.toml` does not
list explicitly. Installing a subset
also installs every dependency those packages need. Excluding a package from the
subset therefore does not uninstall it if another selected package needs it.

The subset is resolved in this order:

1. **Current subset**: your local choice, saved in `.pixi/subset.toml`. It is
   specific to the checkout and the environment, persists across commands and is
   not committed.
2. **Default subset**: the selection recommended by the workspace, committed in
   the workspace manifest (`pixi.toml`, or `pyproject.toml`):

   ```toml
   [tool.pixi-subset.environments.dev]
   default-subset-packages = ["core", "math", "planner"]
   ```

   Names that are not part of the environment on the current platform are
   skipped with a warning, so the same list can be shared across platforms.

3. Otherwise, all the packages declared for the environment.

Installing never changes the subset; only `insert`, `exclude` and `reset` do.

## Commands

| Command | Purpose |
| --- | --- |
| `pixi subset insert <PACKAGES>...` | Insert packages into the current subset. `--all` selects every package. |
| `pixi subset exclude <PACKAGES>...` | Exclude packages from the current subset. `--all` empties it. |
| `pixi subset reset` | Drop the current subset and go back to the default subset. |
| `pixi subset show` | Show the packages explicitly selected in the subset. |
| `pixi subset list` | List the subset packages and all their dependencies, as locked, whether or not they are installed. |
| `pixi subset install` | Install the subset. |
| `pixi subset run`, `shell`, `shell-hook` | Install the subset, then behave like the Pixi command. |
| `pixi subset tree` | Show the dependency tree of the subset. |
| `pixi subset doctor` | Report what the installed Pixi supports. |

Use `-e/--environment` to choose the environment. The commands shared with Pixi
accept the same arguments as the Pixi command, written after the command name.

To see which Pixi commands are run on your behalf, set `PIXI_SUBSET_TRACE=1`:
each command is printed to stderr before it is executed.

## Install

```sh
git clone https://github.com/gbionics/pixi-subset
pixi run install-as pixi-subset
```

This places `pixi-subset` in `$PIXI_HOME/bin` (`~/.pixi/bin` by default), where
Pixi finds it as `pixi subset`.

## Limitations

`pixi-subset` installs through `pixi install --only` and is tested with Pixi
0.85 and 0.86, whose selective installation has known gaps:

- Pixi does not notice that the subset changed and skips the installation
  ([prefix-dev/pixi#7561](https://github.com/prefix-dev/pixi/issues/7561)). As a
  workaround, `pixi subset` deletes Pixi's
  `conda-meta/.pixi-environment-fingerprint` marker in the environment before
  and after installing.
- Removing unselected packages (`--prune`) is not supported yet.

See [agent-docs/pixi-cli-gaps.md](agent-docs/pixi-cli-gaps.md) for details.

## License

Copyright (c) 2026 Generative Bionics S.R.L. BSD-3-Clause.
