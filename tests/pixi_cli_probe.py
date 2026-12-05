#!/usr/bin/env python3
# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Non-destructive upstream reproduction, using only tiny temporary local packages.

python tests/pixi_cli_probe.py /path/to/pixi
Outputs observations; bugs are not required to persist on future Pixi versions.
"""
import json
from pathlib import Path
import shutil
import subprocess
import sys
from conda_fixture import installed, workspace

pixi = shutil.which(sys.argv[1] if len(sys.argv) > 1 else 'pixi')
if pixi is None:
    raise SystemExit('Pixi executable not found')
pixi = str(Path(pixi).resolve())
report = {'version': subprocess.check_output([pixi, '--version'], text=True).strip()}
report['missing_options'] = {}
for verb in ('install', 'run', 'shell', 'shell-hook', 'list', 'tree'):
    help_text = subprocess.check_output([pixi, verb, '--help'], text=True)
    requested = ['no-prune', 'prune'] if verb == 'install' else []
    report['missing_options'][verb] = [f'--{name}' for name in requested if f'--{name}' not in help_text]

info_help = subprocess.check_output([pixi, 'info', '--help'], text=True)
report['missing_options']['info'] = [] if '--platform' in info_help else ['--platform']
report['note'] = 'Native retention/pruning controls are proposed extensions. Rattler-backed inventory and graph views do not require subset-file or list --installed.'

with workspace() as graph:
    def call(*args):
        result = subprocess.run([pixi, *args, '--no-config', '--manifest-path', str(graph.manifest)], capture_output=True, text=True)
        assert result.returncode == 0, (args, result.stderr)
        return result.stdout
    call('install', '--frozen', '--only', 'planner')
    report['first_only_planner'] = installed(graph.root)
    call('install', '--frozen', '--only', 'perception')
    report['second_only_perception'] = installed(graph.root)
    report['selection_change_installed_perception'] = 'perception' in installed(graph.root)
    listing = json.loads(call('list', '--json', '--no-install', '--frozen'))
    report['native_list_no_install_names'] = sorted(p['name'] for p in listing)
    report['native_list_matches_prefix'] = report['native_list_no_install_names'] == installed(graph.root)

with workspace() as graph:
    # Install an inventory-only package, remove it from the workspace resolution,
    # then show whether selective installation keeps it. Never touch a real prefix.
    graph.manifest.write_text(graph.manifest.read_text().replace('[dependencies]', '[dependencies]\noutsider = "*"'))
    graph.lock['packages'].append(graph.outsider)
    graph.lock['environments']['default']['packages'][graph.platform].append({'conda': graph.outsider['conda']})
    graph.lockfile.write_text(json.dumps(graph.lock))
    call('install', '--frozen')
    report['before_removing_outsider_from_lock'] = installed(graph.root)
    graph.manifest.write_bytes(graph.before[0])
    graph.lockfile.write_bytes(graph.before[1])
    call('install', '--frozen', '--only', 'planner')
    report['after_only_with_inventory_outside_lock'] = installed(graph.root)
    report['outside_lock_inventory_retained'] = 'outsider' in installed(graph.root)

with workspace() as graph:
    # --only with no values is not an explicit empty-root representation.
    empty = subprocess.run([pixi, 'install', '--frozen', '--only', '--no-config', '--manifest-path', str(graph.manifest)], capture_output=True, text=True)
    report['empty_only_exit_code'] = empty.returncode
    report['empty_only_installed'] = installed(graph.root)
    call('install', '--frozen')
    report['omitting_only_installed'] = installed(graph.root)

print(json.dumps(report, indent=2))
