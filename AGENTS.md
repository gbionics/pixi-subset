# Contributor and agent guidance

## Architecture

- Project-owned code is Copyright (c) 2026 Generative Bionics S.R.L., BSD-3-Clause.
  Preserve notices in LICENSE and THIRD_PARTY_NOTICES.md. README is user-facing;
  architecture, constraints and maintenance notes belong here.
- Use Rust, clap for extension selection commands, and miette diagnostics.
- NO Pixi Git/internal Rust dependencies. Released rattler_lock,
  rattler_conda_types and pep440_rs are permitted for read-only lock traversal,
  Conda inventory, MatchSpec parsing and version checks.
- The user explicitly chose **external pixi install --only** for installation,
  retaining checks for native limitations. Do not introduce a Rattler/uv installer,
  rewrite the workspace manifest/lock, create a shadow workspace, or invalidate
  private Pixi prefix/fingerprint metadata to work around bugs.
- src/cli.rs retains raw OsStrings and queries live help for option arity, not a
  pinned native schema. Preserve unknown/new flags and the run command boundary.
- src/pixi.rs invokes Pixi and discovers workspace metadata via info --json.
  src/locked.rs reads runtime graphs and Conda inventory. distributions.rs reads
  dist-info/egg-info metadata without executing Python or .pth files.
- operations.rs plans per-environment selections, preflights retention, invokes
  external install --only and verifies before run/shell. views.rs implements
  actual inventory and selected graph views using Rattler/native JSON.
- PyPI marker/extras edges come from native tree --json --no-install --frozen;
  do not reimplement Pixi marker interpretation. Retain the Python interpreter's
  own Conda closure. Source runtime edges come from Rattler lock records; source
  build/host package pools remain untouched for native Pixi.
- Source/PyPI packages must not be categorically rejected. Verify what metadata
  permits: binary Conda version/build/build-number/available hashes, source full
  record version/build or partial presence, PyPI version or unversioned presence.
  Build freshness and artifact verification stay with Pixi; never overclaim them.

## State and installation invariants

- Selection changes only affect .pixi/subset.toml. Defaults are pixi-subset.toml
  beside the discovered manifest. State is per checkout and named environment.
- Missing override means defaults or declared roots from native info. Explicit []
  means empty. include --all is a snapshot. Removed roots remain visible and can
  be excluded/reset; never silently drop them.
- Read the full immutable lock; never solve. Native install uses --frozen by
  default or the explicit --locked/native policy settings. Temporary --only roots
  must stay within the saved selection closure. Skip filters stay native.
- All operations use the ordinary prefix, including detached-prefix config.
  Empty additive selections make no install call. Do not treat omitted --only as
  empty: native omission installs everything.
- Default retention includes Conda and Python inventory absent from the lock.
  Refuse native installation up front when that inventory could be removed and
  native --no-prune is absent. Also check unchanged retained versions afterward.
- --prune requires a native pruning option, absent in 0.86. Empty pruning needs
  an explicit native empty-root control. Never remove prefix files ourselves.
- A native success exit code does not establish materialization. Verify required
  records and stop before run/shell on missing/wrong versions. Detect native
  changed --only cache failures; do not repair private metadata or claim rollback.
- Native argument forwarding must not silently drop unknown install arguments.
  Run uses a native no-install dry run before installation to validate arguments
  and task resolution. Release the state lock before children/interactivity.
- Plan static task dependencies across named environments via native task JSON;
  ambiguous/default-environment/templated/explicit-platform plans require a native
  resolved-plan export and must fail before installation. --skip-deps does not
  bypass root task environment checks. --executable bypasses task lookup.
- Avoid concurrent ordinary Pixi/subset operations: preflight inventory and the
  native installer do not share one transaction. Refuse populated-prefix platform
  switches that could let native Pixi replace unmanaged files.
- Scripts have independent environments/lock policy and bypass workspace subset
  management. No-install/as-is/dry-run bypass materialization, not verification
  claims that a subset was previously installed. Preserve stdout/stderr/exit codes.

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

Build-debug precedes Python integration tests. smoke.py uses real native Pixi
and tiny offline archives for fresh selective installation, actual inventory,
retention, task environments, empty selections and guards against the 0.86 cache
bug. It also checks native source/PyPI graph JSON and marker filtering.

Mock tests cover raw forwarding, native failures and source/PyPI delegation.
Metadata/postcondition fixtures are not claims of live backend builds or wheel
installation. Keep those validation scopes explicit. probe-pixi reports native
observations instead of requiring bugs to persist on later releases.

No pinned CLI option inventory is maintained: audit compares installed native
help with delegated help. New display semantics may require local renderer work.
Keep docs/pixi-cli-gaps.md, doctor and README consistent with actual behavior.

## Toolchain and publishing

- Manifest constraints use lower bounds; Cargo.lock/pixi.lock record exact versions.
  Rust/Python/pkgconf come from the cached Pixi environment; no separate rustup or
  setup-python in CI. Read-only Rattler crates do not need a native installer TLS
  stack or an explicit C compiler.
- install-as/install-debug-as build first and use scripts/install.py. Respect
  Cargo target variables, PIXI_HOME and --dest. Resolve executables using
  shutil.which and resolve home defaults lazily for Windows test environments.
- Existing authorization to update traversaro/pixi-subset:first persists. Do not
  force-push or overwrite unrelated remote changes. No upstream issue/comment
  publication without explicit authorization.
