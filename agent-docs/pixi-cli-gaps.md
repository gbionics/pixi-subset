# Remaining native Pixi CLI gaps

Installation stays with the installed `pixi install --only`. Published Rattler
crates read the lockfile, traverse Conda dependencies and inspect prefix records;
Python distribution metadata is read without executing Python. Source and PyPI
packages are not categorically rejected: native Pixi owns their builds and
installation, while its public tree JSON supplies marker-aware PyPI edges.

This path now supports fresh subsets, locked subset listing, dependency trees,
empty additive selections and static cross-environment tasks on Pixi 0.85 and 0.86. It no
longer requires the previously proposed --subset-file / list --installed options.
The remaining gaps below are checked rather than emulated with private APIs.

## Required upstream fixes or controls

| Gap | Current wrapper behavior | Upstream improvement |
| --- | --- | --- |
| Changed --only can return success without installing new roots | Delete conda-meta/.pixi-environment-fingerprint before and after native install (prefix-dev/pixi#7561); the result is not verified afterwards | Selection-aware installation fingerprints/revalidation; a public reliable force-revalidation control could be a workaround |
| Installed packages absent from the lock can be removed | Not checked: native installation may remove them | An additive retention control such as **proposed** --no-prune, covering Conda and Python distributions outside the lock |
| --only retains other locked packages rather than pruning | --prune fails if native install does not advertise it | A native exact-pruning control such as **proposed** --prune, preserving unmanaged files |
| No native empty-root representation | Empty additive install is a no-op; empty pruning is rejected | An explicit empty roots argument/file representation for native pruning |
| Native info exports roots for its selected platform | Require a saved selection when targeting another platform | Target-specific declared-root export from info --json |
| Task list is not an authoritative resolved execution plan | Plan static task dependencies; reject ambiguous/default-environment/templated/explicit-platform cases | A read-only resolved task-plan JSON API, including each reached environment/platform |

The proposed --no-prune / --prune names are **not available in Pixi 0.85 or 0.86**.
The wrapper checks installed capabilities instead of assuming a future version
implements a particular behavior. Their presence alone is not behavioral proof.

## Executable reproduction

```sh
pixi run probe-pixi
# or choose an executable:
python tests/pixi_cli_probe.py /path/to/pixi
```

The probe uses tiny local archives and temporary workspaces, frozen installation,
and no existing user prefix. [pixi-0.86-probe.json](pixi-0.86-probe.json) records
observations from Pixi 0.86.0 on Linux. It reports observations, not assertions that
upstream bugs must persist on newer versions.

### Changed selection revalidation

For planner -> math and perception -> math in a fresh prefix:

```sh
pixi install --frozen --only planner
pixi install --frozen --only perception
```

Both return success. Actual inventory after the second invocation is still
math, planner; perception is missing. A subsequent ordinary full install
hits the same cached full-lock fingerprint (prefix-dev/pixi#7561).

The subset wrapper works around this by deleting
conda-meta/.pixi-environment-fingerprint in the prefix before native install,
so the changed selection is revalidated, and again afterwards, so the partial
prefix is not recorded as a complete environment for ordinary pixi install. The
result is not verified afterwards.

### Retention outside the resolution

Install an environment containing outsider, remove outsider from its manifest
and lock, then run install --frozen --only planner. Native Pixi removes outsider.
Other locked packages outside the --only closure remain installed. Thus --only
neither guarantees unconditional retention nor implements exact pruning. --skip
cannot protect arbitrary inventory-only packages absent from the resolution.

The wrapper does not inspect the environment before or after installation, so
it neither prevents nor reports this. The only metadata invalidation is the
fingerprint reset described above. Do not concurrently synchronize the same
prefix with other Pixi processes.

### Empty roots and inventory

install --only without a value is a CLI error (exit 2). Omitting --only installs
the full environment. The wrapper never substitutes the latter for empty roots.
An empty additive selection is safe without an installer call; empty pruning
still needs upstream support.

With only planner/math installed, list --json --no-install --frozen reports the
full lock's graphics/gui/math/perception/planner. subset list filters that
output to the locked closure of the selected roots; it reports what a subset
install materializes, not what is currently installed.

## Source and Python packages

Source builds and PyPI installation are always delegated to Pixi. The wrapper
does not implement a second build system, wheel installer or marker evaluator.
Native tree JSON evaluates PyPI markers and extras. Rattler runtime traversal
leaves the full lock and source build/host data unchanged.

The wrapper does not check installed archives, distributions or source
freshness against the lock; see [CLI compatibility](cli-compatibility.md).
