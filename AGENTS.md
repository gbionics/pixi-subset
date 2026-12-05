# Contributor and agent guidance

## Architecture

- Project-owned code is Copyright (c) 2026 Generative Bionics S.R.L., BSD-3-Clause.
  Preserve third-party notices in LICENSE and THIRD_PARTY_NOTICES.md.
- README is for users. Architecture, invariants and test instructions belong here.
- Use Rust, clap for extension selection commands, and miette diagnostics.
- All Pixi operations MUST invoke the installed executable. Never add pixi_core,
  pixi_cli, Pixi manifest/config libraries, Rattler or uv installer dependencies.
  Do not parse/rewrite Pixi manifests or lockfiles, create shadow workspaces,
  manipulate prefix records/fingerprints, or fall back to an embedded installer.
- src/cli.rs handles extension controls and retains raw OsStrings. Inspect native
  help for option arity, not a pinned schema or a native flag allowlist. Preserve
  run's command boundary, unknown/new flags and native validation.
- src/pixi.rs launches Pixi, discovers metadata through info --json, and checks
  capabilities. src/main.rs orchestrates; src/state.rs persists selections.
- The --subset-file / --no-prune / --prune / --installed contract is a PROPOSAL,
  unavailable in Pixi 0.86. Fail clearly before installation if controls are
  missing. Do not claim mock behavior proves native implementation support.
- docs/pixi-cli-gaps.md and its observed JSON report explain exact limitations.
  Matching flag names alone cannot prove native behavioral correctness.

## State and execution invariants

- Selection changes only affect .pixi/subset.toml. Defaults are pixi-subset.toml
  beside the discovered manifest. State is per environment and checkout.
- Missing override means defaults, or native declared roots if no defaults.
  Explicit [] means empty. include --all snapshots currently reported roots.
  Removed roots stay visible and can be excluded/reset; never silently drop them.
- All operations use the ordinary workspace prefix. Retain installed packages by
  default, including inventory absent from the lock. --prune is opt-in and must
  preserve unmanaged files. --prune conflicts with non-installing passthrough.
- Native Pixi must own resolution, source builds, dependency traversal, platform
  interpretation, activation and task graphs, including each reached environment's
  own subset. The effective snapshot includes all declared named environments.
- Snapshot files are temporary, closed before native reads (also Windows), and
  deleted on normal child success/failure. Release the state lock before the child.
- Scripts have independent environments/lock policy and bypass workspace subsets.
  Frozen is default for workspace calls; explicit locked/frozen flags or native
  environment variables retain their meaning. no-install/as-is/dry-run bypass
  materialization; no-install does not mean a selected environment was installed.
- Native stdout/stderr and exit failures must propagate. Keep diagnostics off
  activation stdout. Do not send messages or publish upstream issues unless asked.
- Existing authorization to update traversaro/pixi-subset:first persists in this
  conversation; do not overwrite unrelated remote changes or force-push.

## Verification

```sh
pixi run fmt
pixi run lint
pixi run test
pixi run build-debug
pixi run test-scripts
pixi run smoke
pixi run audit-options
pixi run probe-pixi
```

Build-debug must precede Python integration tests. Unit tests cover selection
state and lexical boundaries. test_wrapper.py compiles a tiny launcher for a
Python mock with the proposed capabilities; this is a protocol test only.
Test new native options, Unicode/OS arguments, independent script calls, stale
roots, empty selections, repeated environments, defaults, failure cleanup,
state-lock release, and fail-closed behavior before any installation.

smoke.py uses real Pixi and tiny offline local archives to check native metadata,
selection persistence, unchanged manifests/locks/prefixes, help forwarding and
clear failures for unsupported subset operations. It does not claim installation
works on 0.86. pixi_cli_probe.py reproduces native behavior in throwaway workspaces:
changed --only selection, inventory-only retention, empty --only and list semantics.
Report observations without asserting upstream bugs must persist forever.

No pinned CLI option snapshot is maintained; audit-options compares the actual
installed executable's help with delegated help. When upstream changes the public
subset contract, adapt the wrapper and behavioral tests together.

## Toolchain and CI

- pixi.toml dependencies use lower bounds; pixi.lock and Cargo.lock retain exact
  versions. Rust/Python/pkgconf come from the cached Pixi environment. No separate
  setup-python or rustup/dtolnay installation in CI.
- The wrapper is pure Rust and no longer needs OpenSSL or an explicit C compiler.
- install-as / install-debug-as tasks build first, then scripts/install.py copies
  the binary. Respect Cargo target variables, PIXI_HOME and --dest.
- Resolve executable names with shutil.which; Path.resolve on bare pixi yields
  a nonexistent workspace/pixi path. Resolve home defaults lazily when PIXI_HOME
  exists, including Windows environments without home variables.
