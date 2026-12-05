# Contributor and agent guidance

## Project conventions

- Project-owned code is Copyright (c) 2026 Generative Bionics S.R.L., BSD-3-Clause.
  Preserve third-party copyrights and licenses. See THIRD_PARTY_NOTICES.md.
- Keep README.md focused on installing and using the extension. Put architecture,
  implementation constraints, testing instructions and maintenance notes here.
- Follow Pavel Zwerschke's Rust extension conventions: clap, native Pixi global
  options, miette diagnostics, tracing to stderr, and pinned Pixi/Rattler
  dependencies. CLI composition is in src/cli.rs, orchestration in src/main.rs,
  selection persistence in src/state.rs and installation in src/install.rs.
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

- Embedded APIs and native CLI definitions target Pixi v0.86.0. src/cli.rs
  composes the six native schemas with management commands; do not reintroduce
  a manually maintained subset of flags. Preserve aliases, native validation,
  OsString argument values and the run command's positional boundary.
- src/views.rs delegates metadata/tree generation, then constrains output to
  installed inventory / the selected closure, including inverted graphs.
- Full lock resolution is preserved. Default is frozen; --locked validates the
  full lock before narrowing. Native script modes are delegated independently.
- Only install has --only in Pixi 0.86. Guard run/shell activation with --as-is
  after materialization instead of forwarding unsupported --only flags.
- The installer fingerprint must describe the actual runtime view: narrow first,
  then merge/protect installed inventory unless pruning. Never delete the prefix.
- Empty selection is explicit. Python must be an internal traversal root when
  needed so its conda dependencies are retained. Preserve source build/host data.
- Recheck reqwest-middleware and version-ranges patches when bumping Pixi.
- Release the extension state lock before starting interactive child processes.

## Build and verification

```sh
cargo fmt --all --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
python tests/smoke.py target/debug/pixi-subset /absolute/path/to/pixi
python -m unittest discover -s tests -p 'test_*.py'
python tests/audit_options.py /absolute/path/to/pixi /absolute/path/to/pixi-subset --check tests/fixtures/cli-options-0.86.0.json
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
that live source builds or live PyPI downloads have been tested. Use the actual
check results and GitHub Actions status when reporting validation; the presence
of a workflow alone does not establish that it has passed.

For constrained hosts use an on-disk CARGO_TARGET_DIR, CARGO_BUILD_JOBS=1,
CARGO_INCREMENTAL=0 and the existing debug=0 profile. Building Pixi core has a
large dependency tree. Do not commit generated artifacts or change behavior to
work around a temporary build resource limit.

## CLI compatibility maintenance

- Run the audit against Pixi 0.86 and the real extension binary. Every upstream
  advertised option must be present. Update the inventory when the pinned
  native schema changes; matching names alone do not prove forwarding semantics.
- Keep regression tests for aliases, repeated environments, config source/TLS/
  offline flags, regex positionals, temporary filters, JSON/list fields,
  inverted trees and dry-run/no-install avoiding materialization.
- Scripts are a separate native environment, not a way to mutate checkout state.
- User-facing behavior differences belong in docs/cli-compatibility.md.

## CI and toolchain

- All pixi.toml constraints use lower bounds. pixi.lock intentionally records
  exact resolved versions. Keep both Cargo.lock and pixi.lock up to date.
- setup-pixi installs/caches/activates the locked environment. Do not separately
  download Rust via rustup/dtolnay or Python via setup-python. All checks use
  pixi run. Rustfmt and Clippy are included in the Pixi Rust distribution.
- Use pkgconf, not the older pkg-config package. Linux's C compiler and CC=cc
  come from the same environment as Rust to match its glibc sysroot. Cached C
  objects built with a host compiler may need rebuilding when switching tools.
- CI's original Linux/macOS smoke failure resolved the bare word pixi with
  Path.resolve(), yielding a nonexistent workspace/pixi path. Resolve executable
  names with shutil.which; test both command names and explicit paths.
- CI's original Windows failure eagerly evaluated Path.home() as the default
  argument of os.environ.get even when PIXI_HOME was set and the test environment
  had no home variables. Resolve the default lazily; test with Path.home failing.
- Source fixture provenance remains Pixi v0.84.2; its format is tested with the
  upgraded parser. It is not proof of a live source build or PyPI download.
