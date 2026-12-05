# CLI compatibility

pixi-subset invokes your installed `pixi` executable for all Pixi operations.
No Pixi CLI schema is compiled into the extension. Native --help is forwarded
verbatim; required option arity is discovered from that executable's help only
to locate wrapper controls and the run-command boundary. Native arguments are
forwarded as their original OsStrings, without canonicalization or shell parsing.
New native flags are not rejected against a fixed allowlist.

Use canonical commands or the familiar aliases i, r, s, ls and t. Put native
options after the verb. Put extension `--pixi PATH` before the verb. Workspace
selection options may precede the verb. --prune before run's first command word
belongs to the wrapper; after the command word or -- boundary it belongs to the
command. --no-install, --as-is, --dry-run and a bare run do not materialize a
selection. Explicit no-install and native lock-policy environment settings are
respected. Script modes use the native script environment unchanged.

The read-only `pixi info --json` response supplies workspace discovery and roots.
Persistent overrides remain .pixi/subset.toml; defaults remain pixi-subset.toml.
An effective snapshot is closed before the child reads it, is removed on normal
success/failure, and is not retained as state. The state lock is released before
starting an interactive child. Child stdout, stderr and failure codes are
preserved (Unix signals use conventional 128+signal exit status).

**Pixi 0.86 does not provide the native capabilities required for faithful subset
execution.** All materializing calls fail before discovery/snapshot creation when
required controls are absent. list requires actual installed inventory; tree
requires native root filtering. These operations are also blocked when missing.
Help and explicit non-installing/script passthrough remain available.

See [the upstream gap report](pixi-cli-gaps.md) for missing/proposed flags,
selection-cache bugs, the roots-file contract and executable reproductions.
Use `pixi subset doctor` to inspect installed capabilities. No minimum executable
version is assumed to imply behavioral support; flags and native semantics form
the boundary. We no longer regenerate a version-specific CLI inventory.
