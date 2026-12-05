# Pixi 0.86 command compatibility

The six wrapped verbs reuse Pixi 0.86.0's Rust CLI definitions, including short
flags, hidden aliases, conflicts, value parsers, and native help. Configuration
and operational arguments are forwarded without shell interpolation. A
regression inventory compares every advertised long option on install, run,
shell, shell-hook, list and tree; it fails if any upstream option is missing.

| Verb | Scope and forwarding |
| --- | --- |
| `install` | Apply each environment's selection; support repeated `-e`, `--all`, named/physical platforms, native config, `--only`, `--skip`, `--skip-with-deps`, `--locked` and `--frozen`. |
| `run` | Materialize all reached task environments, then forward native arguments with `--as-is`; preserve the command's argument boundary. `--no-install`, `--as-is`, `--dry-run`, or no task skip materialization. |
| `shell` | Materialize, then forward configuration, activation and prompt flags with `--as-is`. Honor no-install controls. |
| `shell-hook` | As for shell, including shell selection and JSON output. Native shell value validation happens before installation. |
| `list` | Query native metadata without installing, then restrict to actual installed inventory. Support regex, explicit-only filter, platform, native JSON/alias, sort order and every native field. Metadata from the prefix overrides locked version/build data. |
| `tree` | Query the native dependency graph without installing, then restrict to the selection's dependency closure. Support regex, inverted trees, platform and JSON. |

## Intentional subset behavior

- Default lock policy is frozen. `--locked` validates the full workspace before
  narrowing materialization. Subset operations do not solve/update the workspace
  manifest or lockfile. Native script invocations are independent and retain
  their own lock policy.
- `--only` is an install option in Pixi 0.86, not an option of run or shell.
  The extension does not forward a nonexistent option to those verbs. It uses
  Pixi's install filtering in the materialization phase, followed by guarded
  native operations. The in-memory view preserves source build/host records.
- Temporary install filters must stay within the saved selection's closure;
  they never change selection state. `--skip` / `--skip-with-deps` can deliberately
  produce an incomplete environment, just as their native counterparts can.
- Installed packages remain by default; `--prune` opts into removal. An empty
  selection never means upstream's empty `--only` (which would install everything).
- `--all` on install visits each compatible named environment. This is separate
  from management's `include --all` / `exclude --all`.
- Scripts (`--script`, stdin/URL scripts and experimental modes) are delegated
  unchanged. Their environments belong to the script rather than the checkout's
  selection; workspace subset state is neither read nor changed for them.
- Package listings include retained packages outside the saved roots, including
  installed packages outside the lock. JSON uses native metadata where available
  and adds actual inventory. Unknown metadata stays absent; text is tab-separated
  rather than Pixi's aligned/colorized table.
- Tree JSON retains Pixi's node schema and text uses the same tree relationships.
  Ancestors outside the selection are removed from inverted views.
- The deprecated hidden `--no-lock-file-update` is rejected with a deprecation
  error before materialization, matching the native operation's rejection.
- `--no-progress` also hides embedded installer progress; `--color` controls
  embedded diagnostics and tracing, respecting `NO_COLOR` / `FORCE_COLOR`.
- `--pixi` and materializing verbs' `--prune` are extension-specific additions.

## Keeping coverage current

`tests/audit_options.py` compares actual --help output and verifies there are no
missing advertised options. `tests/fixtures/cli-options-0.86.0.json` records that
inventory. Rust tests check native aliases, repeated environments, configuration
flags and trailing command arguments. The integration test exercises forwarding,
no-install/dry-run behavior, temporary filters, list options, inverted JSON trees,
named environments, and selection/materialization invariants.

Upstream definitions: [Pixi v0.86.0](https://github.com/prefix-dev/pixi/tree/v0.86.0/crates/pixi_cli/src).
