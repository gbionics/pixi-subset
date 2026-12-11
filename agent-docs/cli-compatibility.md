# CLI compatibility

The installed Pixi executable owns installation, source builds, Python package
installation, activation and command execution. Only released rattler_lock,
rattler_conda_types crates are linked for read-only planning. The installed environment is not
inspected. No Pixi Git dependencies, private prefix metadata manipulation beyond
the fingerprint reset described below, lockfile rewriting, shadow workspace or independent installer is used.

## Delegation

Native --help is forwarded verbatim. Required option arity comes from installed
help, not a compiled Pixi schema. Original OsString arguments are retained,
including new native options, repeated options, short spellings and the run
command boundary. Canonical verbs and i/r/s/ls/t aliases are accepted. --pixi
belongs before the verb. Put native options after the verb.

Install delegates the original arguments after replacing workspace/environment
routing and --only roots. Temporary --only must be inside the saved closure;
--skip and --skip-with-deps remain native options. Repeated environments and --all are materialized individually.

Run validates arguments/task resolution with a native dry run and installation
disabled before materialization. Common configuration/install options are
projected onto install using its live help. Run/shell/shell-hook execute with
native installation disabled after all reached prefixes are installed.
The state lock is released before child processes. Native stdout/stderr and
failure status propagate; Unix signals use conventional 128+signal exit codes.

No-install/as-is/dry-run and script modes retain their documented bypass behavior.
Scripts own their environment and lock policy. Frozen is the default for workspace
calls. Explicit locked/frozen flags and native lock-policy environment variables
are respected. --locked checks the full workspace before use, not a narrowed lock.

## Read-only Rattler operations

Workspace roots, prefixes and selected platforms come from pixi info --json.
Rattler reads the complete lock, takes environment/platform runtime references,
and traverses Conda MatchSpec dependencies without solving. Source build/host
records remain untouched for native Pixi to consume. PyPI edges come from native
marker/extras-aware tree JSON; a selected PyPI package also requires the locked
Python interpreter and its Conda dependency closure.

List prints the locked closure of the selected roots, i.e. what subset install
materializes, whether or not it is installed. The prefix is not read. Default-field
rows of binary Conda records come from the lock; JSON, other fields and
source/PyPI records come from native list --json --no-install filtered to that
closure. Text is an aligned table in the layout and colors of native list.
Native field names are read from help; new display semantics may require renderer
changes even though execution arguments are not restricted to a pinned schema.

Tree queries native JSON and restricts it to the saved closure, including inverted
ancestors. JSON retains native node metadata. Explicit target defaults need an
explicit selection if info's roots describe a different selected platform.
Switching a populated prefix to a different platform is refused because native
Pixi can replace that prefix and discard unmanaged files.

## Verification boundaries

The result of native installation is not verified: a successful exit code is
trusted for the requested packages, for packages retained outside the subset and
for pruning. Artifact hashes and rebuild/source freshness are native Pixi's job.
The only private Pixi metadata touched is conda-meta/.pixi-environment-fingerprint,
deleted before and after native install as the prefix-dev/pixi#7561 workaround.
The environment is not inspected before installing either: installed packages
absent from the lock can be removed by native installation. Empty additive
selections make no install call.

Task planning uses native task-list JSON. Simple cross-environment dependencies
are supported. Ambiguous feature definitions, unresolved default environments,
templated dependencies and explicit-platform task plans need an authoritative
native resolved-plan export; they fail before materialization. Use an executable
or prepare the environments explicitly where appropriate.

See [the CLI gap report](pixi-cli-gaps.md) and `pixi subset doctor`. Capability
names in help alone do not prove behavioral correctness. Tests using source/PyPI
fixtures and a mock installer verify planning and delegation;
they are not claims of live backend builds or wheel installations.
