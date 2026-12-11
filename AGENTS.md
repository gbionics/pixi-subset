# Contributor and agent guidance

## Architecture

- Project-owned code is Copyright (c) 2026 Generative Bionics S.R.L., BSD-3-Clause.
  Preserve notices in LICENSE and THIRD_PARTY_NOTICES.md. README is user-facing;
  architecture, constraints and maintenance notes belong here.
- Use Rust, clap for extension selection commands, and miette diagnostics.
- NO Pixi Git/internal Rust dependencies. Released rattler_lock,
  rattler_conda_types are permitted for read-only lock traversal and
  MatchSpec parsing.
- The user explicitly chose **external pixi install --only** for installation. Do not introduce a Rattler/uv installer,
  rewrite the workspace manifest/lock or create a shadow workspace. The single
  authorized exception to "do not touch private Pixi metadata" (user request,
  2026-12-11) is deleting conda-meta/.pixi-environment-fingerprint immediately
  before and after native install, as the workaround for prefix-dev/pixi#7561.
  Drop it once a fixed Pixi is the minimum; do not extend it to other files.
- src/cli.rs retains raw OsStrings and queries live help for option arity, not a
  pinned native schema. Preserve unknown/new flags and the run command boundary.
- src/pixi.rs invokes Pixi and discovers workspace metadata via info --json.
  src/locked.rs reads runtime graphs from the lock. The installed environment is
  never inspected: no conda-meta or dist-info reading.
- operations.rs plans per-environment selections and invokes external
  install --only (no checks of the prefix before or after). views.rs implements
  the locked subset listing and selected graph views using Rattler/native JSON.
- PyPI marker/extras edges come from native tree --json --no-install --frozen;
  do not reimplement Pixi marker interpretation. Retain the Python interpreter's
  own Conda closure. Source runtime edges come from Rattler lock records; source
  build/host package pools remain untouched for native Pixi.
- Source/PyPI packages must not be categorically rejected. Installation, build
  freshness and artifact verification stay with Pixi; never overclaim them.

## User-visible behavior

README is a minimal introduction following prefix-dev/pixi#7118: default subset
([tool.pixi-subset] in the manifest), current subset (.pixi/subset.toml), commands, limitations.
Details that used to be in README are recorded here.

- Commands: insert/exclude `<PACKAGES>...` or `--all`, reset, show `[--json]`,
  doctor `[--json]`, and wrapped install/run/shell/shell-hook/list/tree. Selection
  commands never install, solve or modify the manifest/lock.
- Subset roots may be any package of the locked environment/platform, declared or
  transitive (native --only accepts both). `insert` validates against declared
  names plus the lock; `insert --all` and "no subset configured" still mean the
  declared packages. Default-subset names unavailable on the current platform are
  skipped with a stderr warning (the manifest is shared across platforms); such
  names in the local .pixi/subset.toml are an error (stale subset). Without a
  readable lock, selection commands cannot judge default names and keep them.
- show lists only explicit roots; install adds their runtime closure. Removing a
  root keeps it installed when another selected root needs it.
- Without -e, the environment is `default`, or PIXI_ENVIRONMENT_NAME when inside
  a Pixi shell/run (PIXI_IN_SHELL) of the same manifest (PIXI_PROJECT_MANIFEST),
  as native Pixi does; a variable inherited from another workspace is ignored.
- When a root is a PyPI package, `python` is passed as an extra `--only` root:
  native `--only <pypi package>` installs python but not python's own dependencies
  (checked on 0.85/0.86). PIXI_NO_INSTALL/PIXI_FROZEN/PIXI_LOCKED are set only by
  the exact value `true`, as native clap flags; native rejects other values.
  `--color` is accepted before selection commands and doctor.
- `--pixi PATH` before the subcommand or PIXI_SUBSET_PIXI chooses the executable.
  PIXI_SUBSET_TRACE (not empty/0/false) prints every native command to stderr,
  shell-quoted, before running it; every spawn must go through pixi::trace.
  `-m/--manifest-path`, `-w/--workspace`, `-e/--environment` select the workspace or
  environment. Native options go after the wrapped subcommand; arguments after a
  run command are preserved, including a literal `--prune`.
- Repeated `-e` and install's `--all` use each environment's own selection.
- `--no-install`, `--as-is`, `run --dry-run` and bare `run` bypass materialization;
  `--prune` conflicts with non-installing calls.
- show prints the explicit roots; list prints the locked closure of those roots
  (what `pixi subset install` materializes), whether or not it is installed. list
  never reads the prefix. It renders an aligned table in native `pixi list` layout
  and colors (header, human sizes), or JSON. Green/blue names keep
  the native meaning (explicit Conda/PyPI dependency): subset roots are bold
  bright green/blue (256-color 46/39), other explicit dependencies dark
  green/blue (256-color 28/26); theme colors 32/92 were too similar in practice.
  Roots are exposed in JSON as `in_subset`; `is_explicit` keeps its native meaning. `list --help` is the native
  help with the highlight legend and usage line rewritten; install/run/shell/
  shell-hook helps stay verbatim. Regex,
  `--explicit`, `--fields` and `--sort-by` are applied locally.
- Every native call re-reads the workspace (about 2 s on a 2 MB lock), so avoid
  them: list builds default-field rows of binary Conda records from the lock and
  only calls native `list --json --no-install` for JSON, other fields, or
  source/PyPI records. Native tree JSON is requested only when a selected root is
  a PyPI package, since Conda records never depend on PyPI ones.
- tree renders native tree JSON in native `pixi tree` layout: connected roots (or
  unconnected roots after a blank line with --invert), yellow Conda / blue PyPI
  versions, cyan extras, `(*)` for deduplicated subtrees. Names use the same
  highlight as list (views::name_code) and JSON nodes gain `in_subset`. Its
  --help is the native one with the subset legend inserted before the usage.
- Pixi 0.85 and 0.86 are supported and tested (environments pixi085/pixi086). Natively, changed `--only` can succeed without
  installing the selection (prefix-dev/pixi#7561); the fingerprint reset works
  around it.
  Packages installed but absent from the lock can be removed natively; this is
  not checked. `--prune` is rejected on 0.85/0.86.
- Top-level help mirrors native `pixi --help` layout and colors (`--color`,
  PIXI_COLOR, NO_COLOR). The selection verbs are insert/exclude: `remove` is
  deliberately not used because native `pixi remove` edits the manifest and lock,
  and `add` is avoided for the same reason. `include` and `remove` fail with a
  pointer to insert/exclude.
- Install with cargo install --path . --locked (Rust 1.100+) or
  pixi run install-as NAME [--dest DIR] / install-debug-as NAME.

## State and installation invariants

- Selection changes only affect .pixi/subset.toml, stored as
  [environments.NAME] subset-packages; the earlier `packages` key is still read
  and rewritten on the next selection change. Defaults are read from
  [tool.pixi-subset.environments.NAME] default-subset-packages in the discovered manifest
  (pixi.toml or pyproject.toml; native Pixi ignores [tool] but rejects unknown
  [environments] keys). The manifest is read only, never written. A leftover
  pixi-subset.toml is an error with migration advice, never silently ignored.
  State is per checkout and named environment.
- Missing override means defaults or declared roots from native info. Explicit []
  means empty. insert --all is a snapshot. Removed roots remain visible and can
  be excluded/reset; never silently drop them.
- Read the full immutable lock; never solve. Native install uses --frozen by
  default or the explicit --locked/native policy settings. Temporary --only roots
  must stay within the saved selection closure. Skip filters stay native.
- All operations use the ordinary prefix, including detached-prefix config.
  Empty additive selections make no install call. Do not treat omitted --only as
  empty: native omission installs everything.
- Retention of other installed packages is whatever native install --only does
  (--no-prune is passed when native install advertises it).
- --prune requires a native pruning option, absent in 0.85/0.86. Empty pruning needs
  an explicit native empty-root control. Never remove prefix files ourselves, except
  the fingerprint marker described under Architecture.
- The installed environment is not checked before or after installing (both
  removed at the user's request, 2026-12-11, once the fingerprint reset made
  changed --only selections install): the native exit code is trusted for
  required packages, retained packages and --prune. Do not reintroduce prefix
  scanning without being asked.
- Native argument forwarding must not silently drop unknown install arguments.
  Run uses a native no-install dry run before installation to validate arguments
  and task resolution. Release the state lock before children/interactivity.
- Plan static task dependencies across named environments via native task JSON;
  ambiguous/default-environment/templated/explicit-platform plans require a native
  resolved-plan export and must fail before installation. --skip-deps does not
  bypass root task environment checks. --executable bypasses task lookup.
- Avoid concurrent ordinary Pixi/subset operations on one prefix. Refuse populated-prefix platform
  switches that could let native Pixi replace unmanaged files.
- Scripts have independent environments/lock policy and bypass workspace subset
  management. No-install/as-is/dry-run bypass materialization. Preserve stdout/stderr/exit codes.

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

The tests drive the `pixi` found in the active environment. The default
environment has the newest locked Pixi; `pixi085` and `pixi086` pin the supported
native releases, and CI runs the whole list in each (`pixi run -e pixi085 smoke`).
Add an environment and a CI matrix entry when supporting another release. A
separate non-blocking CI job runs probe-pixi against the newest Pixi release.

Build-debug precedes Python integration tests. smoke.py uses real native Pixi
and tiny offline archives for fresh selective installation, the locked subset listing,
task environments, empty selections and changed subsets (the #7561
fingerprint workaround, including an ordinary full install afterwards). It
also checks native source/PyPI graph JSON and marker filtering.

Mock tests cover raw forwarding, native failures and source/PyPI delegation.
Source/PyPI fixtures are not claims of live backend builds or wheel
installation. Keep those validation scopes explicit. probe-pixi reports native
observations instead of requiring bugs to persist on later releases.

No pinned CLI option inventory is maintained: audit compares installed native
help with delegated help. New display semantics may require local renderer work.
Keep agent-docs/pixi-cli-gaps.md, doctor and README consistent with actual behavior.

## Toolchain and publishing

- Manifest constraints use lower bounds, except the pixi085/pixi086 features that
  pin the native Pixi under test; Cargo.lock/pixi.lock record exact versions.
  Rust/Python/pkgconf come from the cached Pixi environment; no separate rustup or
  setup-python in CI. Read-only Rattler crates do not need a native installer TLS
  stack or an explicit C compiler.
- install-as/install-debug-as build first and use scripts/install.py. Respect
  Cargo target variables, PIXI_HOME and --dest. Resolve executables using
  shutil.which and resolve home defaults lazily for Windows test environments.
- Existing authorization to update traversaro/pixi-subset:first persists. Do not
  force-push or overwrite unrelated remote changes. No upstream issue/comment
  publication without explicit authorization.
