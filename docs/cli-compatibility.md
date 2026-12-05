# Pixi option compatibility

**The corresponding commands do not yet have full option parity.** This audit
uses **Pixi 0.84.2**, the version embedded in the extension. The documentation
and install-as update does not change the Rust command behavior or add the
missing options below.

## What works today

| Subset command | Supported upstream controls | Important gaps |
| --- | --- | --- |
| `install` | Manifest path, one named environment, help, extension logging | Multiple environments, `--all`, platform, temporary filters, config and lock controls. |
| `run` | Named environment, manifest path, `--executable`, `--clean-env`, `--skip-deps`, `--templated`, `--dry-run`, help, extension logging | Config/activation controls, platform, scripts, lock/install controls. A command is required. |
| `shell` | Named environment, manifest path, help, extension logging | Config/activation/prompt and lock/install controls. |
| `shell-hook` | Named environment, manifest path, `--shell`, `--json`, help, extension logging | Config/activation/prompt and lock/install controls. |
| `list` | Named environment, manifest path, `--json`, help, extension logging | Regex, sort order, fields, explicit-only filter, platform, scripts, config and lock/install controls. |
| `tree` | Named environment, manifest path, help, extension logging | Regex, inverted trees, platform, scripts, config and lock/install controls. |

For materializing commands, `--prune` is an extension option. The extension's
`--pixi` selects the external executable. Neither flag is a native Pixi option.

## Behavioral differences behind matching flag names

- `--environment` / `-e`: accepted on all subset commands. Subset install takes
  one environment, while native install accepts repeated `-e` values.
- `--verbose` / `-v` and `--quiet` / `-q`: control the extension's tracing. They
  are not forwarded to child Pixi commands; log levels/defaults are therefore
  not guaranteed to match Pixi's logging behavior.
- `list --json`: reports installed metadata with `name`, `version`, and `kind`.
  Native list reads the locked environment and has a richer JSON schema. Name
  matching here does not imply interchangeable JSON output.
- `run --dry-run` / `-n`: forwarded, but subset materialization happens first.
  This does not provide a no-install preview of a subset operation.
- `shell-hook --shell` / `-s`: forwarded to Pixi. Supported shell values work;
  invalid shell values are diagnosed by the child after subset materialization,
  rather than rejected by the extension's argument parser before installation.
- Unsupported options after `run <COMMAND>` are command arguments, not Pixi
  controls. Place supported subset options before the command.

Installations always use the full workspace lock in frozen mode. This fixed
policy is **not** support for explicitly spelling `--frozen`, checking
`--locked`, or skipping installation with `--no-install` / `--as-is`; those
flags are currently rejected by the subset parser. Using `--as-is` internally
when delegating run/shell is also different from exposing that option to users.

Likewise, `include --all` and `exclude --all` manage the persistent selection;
they do not implement native **install** `--all`. Defaults and selections are
checkout-local, so script operations need an explicit design before support.

## Complete advertised long-option matrix

`yes` means the flag is accepted with the subset scope described in the README.
`partial` means an important difference above. `no` means it is not advertised
or accepted as a subset control. `—` means the option is not present on that
native Pixi verb. This matrix includes inherited global and config options.

| Pixi option | install | run | shell | shell-hook | list | tree |
| --- | --- | --- | --- | --- | --- | --- |
| `--all` | no | — | — | — | — | — |
| `--as-is` | — | no | no | no | — | — |
| `--auth-file` | no | no | no | no | — | — |
| `--change-ps1` | — | — | no | no | — | — |
| `--clean-env` | — | yes | — | — | — | — |
| `--color` | no | no | no | no | no | no |
| `--concurrent-downloads` | no | no | no | no | — | — |
| `--concurrent-solves` | no | no | no | no | — | — |
| `--config-file` | no | no | no | no | no | no |
| `--dry-run` | — | partial | — | — | — | — |
| `--environment` | partial | yes | yes | yes | yes | yes |
| `--executable` | — | yes | — | — | — | — |
| `--experimental` | — | no | — | — | — | — |
| `--explicit` | — | — | — | — | no | — |
| `--fields` | — | — | — | — | no | — |
| `--force-activate` | — | no | no | no | — | — |
| `--frozen` | no | no | no | no | no | no |
| `--help` | yes | yes | yes | yes | yes | yes |
| `--invert` | — | — | — | — | — | no |
| `--json` | — | — | — | yes | partial | — |
| `--locked` | no | no | no | no | no | no |
| `--manifest-path` | yes | yes | yes | yes | yes | yes |
| `--no-completions` | — | no | no | no | — | — |
| `--no-config` | no | no | no | no | no | no |
| `--no-hard-links` | no | no | no | no | — | — |
| `--no-install` | — | no | no | no | no | no |
| `--no-progress` | no | no | no | no | no | no |
| `--no-ref-links` | no | no | no | no | — | — |
| `--no-symbolic-links` | no | no | no | no | — | — |
| `--offline` | no | no | no | no | — | — |
| `--only` | no | — | — | — | — | — |
| `--pinning-strategy` | no | no | no | no | — | — |
| `--platform` | no | no | — | — | no | no |
| `--pypi-keyring-provider` | no | no | no | no | — | — |
| `--quiet` | partial | partial | partial | partial | partial | partial |
| `--run-post-link-scripts` | no | no | no | no | — | — |
| `--script` | no | no | — | — | no | no |
| `--shell` | — | — | — | partial | — | — |
| `--skip` | no | — | — | — | — | — |
| `--skip-deps` | — | yes | — | — | — | — |
| `--skip-with-deps` | no | — | — | — | — | — |
| `--sort-by` | — | — | — | — | no | — |
| `--templated` | — | yes | — | — | — | — |
| `--tls-no-verify` | no | no | no | no | — | — |
| `--tls-root-certs` | no | no | no | no | — | — |
| `--use-environment-activation-cache` | no | no | no | no | — | — |
| `--verbose` | partial | partial | partial | partial | partial | partial |
| `--workspace` | no | no | no | no | no | no |

## Short flags, aliases, and hidden options

| Native spelling | Applicable verbs | Subset status |
| --- | --- | --- |
| `-m` | All | Supported (`--manifest-path`). |
| `-e` | All | Supported; install is limited to one environment. |
| `-h` | All | Supported. |
| `-v`, `-q` | All | Extension logging only, as described above. |
| `-w` | All | Unsupported (`--workspace`). |
| `-a` | install | Unsupported (`--all`). |
| `-p` | install, run, tree | Unsupported (`--platform`); native list offers the long form only. |
| `-s` | install, run, list, tree | Unsupported (`--script`). |
| `-s` | shell-hook | Supported (`--shell`), with deferred value validation. |
| `-x` | run | Supported (`--executable`). |
| `-n` | run | Accepted (`--dry-run`), with materialization beforehand. |
| `-x` | list | Unsupported (`--explicit`). |
| `-i` | tree | Unsupported (`--invert`). |
| `--json-pretty` | list | Unsupported hidden alias of `--json`. |
| `--no-lock-file-update` | run, shell, shell-hook, list, tree | Unsupported; upstream also deprecates/rejects using it as an operation. |

Native `run` and subset `run` also differ when no command is supplied: Pixi can
list tasks, while subset run requires a command. List/tree regex positionals
are unsupported. These positional differences are not counted as missing flags
in the JSON inventory.

## Audit sources

The inventory is recorded in `tests/fixtures/cli-options-0.84.2.json` and can be
regenerated with `tests/audit_options.py`. It compares parser help output;
matching names alone do not establish semantics. The behavior notes and hidden
aliases above were reviewed against the Rust implementations, not inferred from
a name match.

Upstream: [Pixi v0.84.2 command definitions](https://github.com/prefix-dev/pixi/tree/v0.84.2/crates/pixi_cli/src),
[shared CLI configuration](https://github.com/prefix-dev/pixi/blob/v0.84.2/crates/pixi_cli/src/cli_config.rs),
and [configuration arguments](https://github.com/prefix-dev/pixi/blob/v0.84.2/crates/pixi_config/src/lib.rs).
