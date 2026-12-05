# Native Pixi CLI capabilities needed by pixi-subset

The extension now executes the installed `pixi` for every Pixi operation. It no
longer links `pixi_core`, `pixi_cli`, Pixi manifest/config crates or Rattler. This
removes the embedded/external version split. The compatibility boundaries are
native CLI behavior and the workspace metadata returned by `pixi info --json`.

**The options proposed below do not exist in Pixi 0.86.0.** They specify the
upstream interface the wrapper is prepared to use. Equivalent upstream designs
would also work, but would need a small adapter here. Their absence currently
blocks subset install/run/shell/shell-hook/list/tree before any installation.
Selection management, help, scripts, and explicit non-installing execution work.
No silent fallback to installation through internal crates is provided.

## Missing controls

| Proposed control | Commands | Required behavior |
| --- | --- | --- |
| `--subset-file PATH` | install, run, shell, shell-hook, tree | Read per-environment dependency roots without modifying the workspace manifest or lock. Support an explicit empty array. Apply each reached environment's own roots, including task dependencies and source build/runtime dependency closure. |
| `--no-prune` | install, run, shell, shell-hook | Retain installed packages outside the selected closure, **including packages absent from the current lockfile**. Continue to update/install selected packages as required. |
| `--prune` | install, run, shell, shell-hook | Remove managed packages outside the selected closure, including a completely empty selection. Preserve unmanaged files; never replace the whole prefix. |
| `--installed` | list | List actual installed versions/builds, including packages outside the lock. `--no-install` prevents installation but currently still lists the lock's full package set. |

A roots-file option avoids command-line size limits and expresses empty selections
and different roots for named environments. Repeated `--only` on every wrapped
verb, plus a native empty-root and environment-map interface, would be another
possible design. **Currently `--only` exists on install only**, so it cannot be
blindly forwarded to run/shell/list/tree.

### Proposed roots-file contract

The file contains effective selections, not just user overrides:

```toml
version = 1

[environments.default]
packages = ["planner", "perception"]

[environments.dev]
packages = []
```

The wrapper builds this snapshot from native workspace metadata, workspace
selection defaults and checkout overrides. Missing environments must cause an
error if reached, rather than silently reverting to the full environment.
Only environments used by the requested native operation are materialized.
The child must read the snapshot during its invocation, not store a reference to
its temporary path. A stable digest of its effective contents must participate
in installation revalidation.

Native `--only` remains a temporary additional restriction **within** the saved
subset's closure. `--skip` / `--skip-with-deps` retain their native semantics.
Native Pixi must handle platform-specific roots, virtual packages, PyPI markers,
source builds and task graphs. The wrapper must not reimplement those systems.
No manifest/lock rewrite, shadow workspace or prefix-metadata invalidation is an
acceptable substitute. All operations use the workspace's normal prefix.

## Reproduced Pixi 0.86 behavior

Run this self-contained probe from this repository:

```sh
pixi run probe-pixi
# or choose a particular installed executable:
python tests/pixi_cli_probe.py /path/to/pixi
```

It creates tiny local conda archives and temporary workspaces, uses frozen
installation and never touches an existing workspace's prefix. Observations from
Pixi 0.86.0 on Linux are saved in [pixi-0.86-probe.json](pixi-0.86-probe.json).
The probe reports observations instead of requiring bugs to persist in later Pixi.

### Changing --only can incorrectly reuse an installation

For `planner -> math` and `perception -> math`, in a fresh prefix:

```sh
pixi install --frozen --only planner
pixi install --frozen --only perception
```

Both return success. Actual inventory after the second invocation is still
`math, planner`; **perception is missing**. A wrapper cannot rely on the command's
success status to mean the new subset was materialized. This needs an upstream
selection-aware fingerprint/revalidation fix, not just new flag spellings.
A public force-revalidation option could be a workaround, but rebuilding or
reinstalling the full environment is not equivalent to selective installation.

### --only does not provide complete additive/pruning controls

Install a full environment containing `outsider`, remove `outsider` from its
manifest and lock, then run `install --frozen --only planner`. Pixi removes
`outsider`. Packages still represented by the lock but outside the --only closure
remain installed. Thus current --only neither implements unconditional retention
nor exact subset pruning. `--skip` cannot protect arbitrary inventory-only
packages which have disappeared from the resolution.

### An empty selection has no native representation

`pixi install --only` without a value is a CLI error (exit 2). Omitting --only
installs the full environment. Neither expresses an empty dependency-root set,
particularly when pruning an existing prefix to empty. An empty array in the
proposed roots file must mean empty, never the default full environment.

### list --no-install describes resolution, not installed inventory

With only `planner, math` installed, `pixi list --json --no-install --frozen`
reports `graphics, gui, math, perception, planner` from the full lock. A native
installed-inventory mode is needed for subset list; filtering native JSON by
reimplementing inventory discovery would restore an avoidable compatibility
boundary in the extension.

## Metadata and compatibility

`pixi info --json` provides manifest discovery, per-environment conda/PyPI root
names and prefixes, so the wrapper does not parse Pixi manifests or lockfiles.
Currently its roots correspond to Pixi's selected/best platform. Exporting roots
for an explicitly requested platform would make `include --all` targeting a
different platform precise without embedding manifest interpretation. The wrapper
rejects explicit target-platform snapshots if native info lacks this export,
rather than silently using host-platform roots.

`pixi subset doctor [--json]` checks advertised capability names. Presence in
help alone does not establish correct source builds, filtering, task graphs or
pruning; those require upstream behavioral tests. The wrapper's mock tests check
argument/state transfer and guard rails, **not released-Pixi support**. The real
0.86 integration checks exercise management, help, non-installing delegation and
unsupported-operation failures. We do not claim a working subset installer on
0.86 after this refactor.
