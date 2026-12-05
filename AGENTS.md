# Contributor and agent guidance

## Project conventions

- Project-owned code is Copyright (c) 2026 Generative Bionics S.R.L., BSD-3-Clause.
  Preserve third-party copyrights and licenses. See THIRD_PARTY_NOTICES.md.
- Keep README.md focused on installing and using the extension. Put architecture,
  implementation constraints, testing instructions and maintenance notes here.
- Follow Pavel Zwerschke's Rust extension conventions: clap derive,
  clap-verbosity-flag, miette diagnostics, tracing to stderr, and pinned
  Pixi/Rattler dependencies. The CLI source is src/main.rs; selection persistence
  is src/state.rs; installation is src/install.rs.
- Keep changes scoped. Do not publish, push or create a repository unless asked.

## Installation and state invariants

- Selection changes never install packages, solve dependencies, or modify the
  workspace manifest or lockfile.
- State is per environment and checkout, stored in .pixi/subset.toml. Defaults
  are in pixi-subset.toml beside the workspace manifest. Missing override means
  use defaults; an explicit empty array means select nothing.
- Without configured defaults, use all declared roots. include --all is a
  snapshot. Removed manifest roots remain visible in show and can be excluded.
- Preserve the ordinary Pixi prefix, including detached-prefix configuration.
- Default materialization keeps existing packages, including inventory outside
  the workspace lock. --prune opts into removing packages outside the closure.
  Never delete/replace the whole prefix: unmanaged, independently built files
  must survive pruning.
- A task graph can refer to multiple named environments. Materialize each
  reached environment using its own selection before delegating with --as-is.
- Preserve command arguments and child exit statuses. Activation output belongs
  on stdout; diagnostics and tracing belong on stderr.

## Pixi integration

- Embedded installation and external command forwarding target Pixi v0.84.2.
  Do not claim support for all upstream options. See docs/cli-compatibility.md.
- Keep the full lock resolution. Narrow only in-memory runtime references and
  retain source build/host records. Loading a frozen lock must not rewrite it.
- Pixi's --only path fingerprints the full conda record view and can reuse an
  earlier partial install when selection expands. Always narrow the runtime
  view first. For additive installs, merge installed inventory into that view
  and protect inventory from updates/removal. Do not simplify this back to an
  unmodified full lock plus --only.
- Empty --only means full installation upstream. Handle an empty selection
  explicitly; with --prune it must empty the package-managed prefix.
- Upstream PyPI filtering can conservatively retain conditional requirements.
  Its implicit Python augmentation needs Python to be an explicit traversal
  root internally so the interpreter's conda dependencies are retained too.
- The reqwest-middleware shim and version-ranges patch are inherited dependency
  compatibility requirements. Recheck them when bumping the pinned Pixi version.
- The state lock serializes extension operations. It does not coordinate every
  unrelated regular Pixi process; release it before starting interactive children.

## Build and verification

```sh
cargo fmt --all --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
python tests/smoke.py target/debug/pixi-subset /absolute/path/to/pixi
python -m unittest discover -s tests -p 'test_*.py'
python tests/audit_options.py /absolute/path/to/pixi /absolute/path/to/pixi-subset
```

Pixi tasks mirror the usual build/test/lint commands. `pixi run install-as NAME`
first runs the release build, then copies the binary using scripts/install.py.
`install-debug-as` does the same for a debug build. The install script respects
CARGO_TARGET_DIR, CARGO_BUILD_TARGET, PIXI_HOME and --dest.

The smoke test uses real, tiny local conda archives for planner -> math,
perception -> math and gui -> graphics. Keep coverage for expanding a partial
prefix, retaining inventory outside the lock, pruning, unmanaged files, empty
selections, tasks with named environments, defaults, exit statuses, regular
Pixi restoration and byte-for-byte manifest/lockfile preservation.

Source build/host data is tested with tests/fixtures/source.lock, copied from
Pixi v0.84.2 examples/pixi-build/recursive-run-dependencies/pixi.lock. Preserve
its license in tests/fixtures/PIXI_LICENSE. A fixture test does not establish
that live source builds or live PyPI downloads have been tested. The initial
implementation passed nine Rust unit tests, Clippy and the offline smoke test
on Linux; cross-platform CI is supplied, not a claim of an executed CI run.

For constrained hosts use an on-disk CARGO_TARGET_DIR, CARGO_BUILD_JOBS=1,
CARGO_INCREMENTAL=0 and the existing debug=0 profile. Building Pixi core has a
large dependency tree. Do not commit generated artifacts or change behavior to
work around a temporary build resource limit.

## CLI compatibility maintenance

- tests/audit_options.py compares actual --help output for each corresponding
  verb and global options. A name match is only syntactic coverage; review
  behavior and aliases separately, especially list JSON and environment flags.
- Re-run the audit against the pinned release when CLI definitions change.
- Document unsupported options honestly. Do not silently accept or discard them.
  Options that solve/update locks, select scripts instead of a persistent
  checkout, or redefine roots need explicit subset semantics before support.
- Preserve run's trailing argument boundary: flags after the command belong to
  the command, not the extension.

## Documentation/install-as update validation (2026-11-26)

- Rust runtime source was compared against the delivered archive: only project
  copyright/SPDX comments changed. The full Rust build/test suite was not rerun
  for this documentation and Python tooling update.
- `cargo fmt --all --check` passed.
- Nine install-script tests passed; they copy synthetic executables into
  temporary directories, never into the user's PATH.
- Pixi 0.84.2 successfully parsed the task manifest and both install task
  dependencies through `pixi task list --json`.
- The option snapshot was generated and checked against the actual upstream
  executable and a compiled parser-only probe using the verbatim, unchanged
  extension clap definitions and the locked clap versions. The probe exercises
  parsing/help only; do not present it as testing package installation.
- The audit examines 48 distinct advertised long options across six native
  verbs. Short flags, aliases, hidden deprecated controls, and matching-name
  behavior differences are reviewed in docs/cli-compatibility.md.
