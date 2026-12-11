#!/usr/bin/env python3
# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Real-Pixi selective install, Rattler inventory/graph and native limitation guards."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
from conda_fixture import installed, workspace, source_graph, pypi_graph


def executable(value):
    found = shutil.which(value)
    if found is None:
        raise SystemExit(f'executable not found: {value}')
    return str(Path(found).resolve())

binary, pixi = map(executable, sys.argv[1:3])

with workspace() as graph:
    def call(*args, expected=0):
        result = subprocess.run([binary, '--pixi', pixi, '-m', str(graph.manifest), *args], text=True, capture_output=True)
        assert result.returncode == expected, (args, result.stdout, result.stderr)
        assert (graph.manifest.read_bytes(), graph.lockfile.read_bytes()) == graph.before, 'workspace files changed'
        return result
    call('exclude', '--all')
    call('insert', 'planner')
    assert installed(graph.root) == []
    # list reports the locked subset closure before anything is installed.
    assert {p['name'] for p in json.loads(call('list', '--json').stdout)} == {'math', 'planner'}
    call('install', '--definitely-not-a-pixi-option', expected=2)
    call('run', '--definitely-not-a-pixi-option', 'echo', 'unused', expected=2)
    assert installed(graph.root) == [], 'invalid native arguments installed packages'
    call('install', '--')
    assert installed(graph.root) == ['math', 'planner']
    assert {p['name'] for p in json.loads(call('list', '--json').stdout)} == {'math', 'planner'}
    assert {p['name'] for p in json.loads(call('list', '--json').stdout) if p['in_subset']} == {'planner'}
    assert call('list', '--fields', 'name,version', '^planner$').stdout.split() == ['Name', 'Version', 'planner', '1.0']
    assert call('list', '--fields', 'name', '--sort-by', 'size').stdout.split()[1:] in (['math', 'planner'], ['planner', 'math'])
    assert [n['name'] for n in json.loads(call('tree', '--json').stdout)] == ['planner']
    assert [(n['in_subset'], n['dependencies'][0]['in_subset']) for n in json.loads(call('tree', '--json').stdout)] == [(True, False)]
    reverse = json.loads(call('tree', '--json', '--invert', '^math$').stdout)
    assert {n['name'] for n in reverse[0]['required_by']} == {'planner'}
    assert 'subset-task' in call('run', 'hello').stdout
    call('shell-hook', '--shell', 'bash')
    call('insert', 'perception')
    # prefix-dev/pixi#7561: native 0.85/0.86 reports success without installing an
    # expanded selection, because the prefix fingerprint describes the full lock.
    # The wrapper resets that fingerprint, so the changed subset is installed.
    fingerprint = graph.root / '.pixi/envs/default/conda-meta/.pixi-environment-fingerprint'
    assert not fingerprint.exists(), 'fingerprint left behind by a subset install'
    result = call('run', 'echo', 'RUNS_AFTER_VERIFICATION')
    assert 'RUNS_AFTER_VERIFICATION' in result.stdout
    assert installed(graph.root) == ['math', 'perception', 'planner'], installed(graph.root)
    assert not fingerprint.exists()
    # The same holds when native Pixi itself wrote the fingerprint in between.
    native = subprocess.run([pixi, 'install', '--frozen', '--only', 'planner', '-m', str(graph.manifest)], text=True, capture_output=True)
    assert native.returncode == 0, native.stderr
    wrote_fingerprint = fingerprint.exists()
    call('insert', '--all')
    call('install')
    assert set(installed(graph.root)) >= {'graphics', 'gui', 'math', 'perception', 'planner'}, installed(graph.root)
    assert not fingerprint.exists()
    print(f'Changed subsets were installed (native fingerprint present before reset: {wrote_fingerprint})')

with workspace() as graph:
    # A subset install must not leave a fingerprint claiming a complete prefix:
    # an ordinary full install afterwards has to install the rest.
    call('exclude', '--all'); call('insert', 'planner')
    call('install')
    assert installed(graph.root) == ['math', 'planner']
    native = subprocess.run([pixi, 'install', '--frozen', '-m', str(graph.manifest)], text=True, capture_output=True)
    assert native.returncode == 0, native.stderr
    assert set(installed(graph.root)) >= {'graphics', 'gui', 'math', 'perception', 'planner'}, installed(graph.root)

with workspace() as graph:
    # Use a fresh prefix: Pixi 0.85/0.86 may cache the full lock fingerprint even
    # after a partial installation, which is exactly the bug guarded above.
    call('exclude', '--all'); call('insert', 'planner')
    native = subprocess.run([pixi, 'install', '--frozen', '-m', str(graph.manifest)], text=True, capture_output=True)
    assert native.returncode == 0, native.stderr
    call('exclude', 'perception')
    call('install')
    assert set(installed(graph.root)) == set(graph.graph), 'default installation pruned locked inventory'
    unmanaged = graph.root / '.pixi/envs/default/unmanaged.txt'
    unmanaged.write_text('keep')
    prune_help = subprocess.check_output([pixi, 'install', '--help'], text=True)
    if '--prune' not in prune_help:
        error = call('install', '--prune', expected=1)
        assert '--prune' in error.stderr and unmanaged.read_text() == 'keep'
    # Each reached task environment must be prepared from its own selection.
    call('exclude', '-e', 'other', '--all')
    call('insert', '-e', 'other', 'planner')
    assert 'subset-task' in call('run', 'cross').stdout
    assert {p['name'] for p in json.loads(call('list', '-e', 'other', '--json').stdout)} == {'planner', 'math'}
    call('install', '-e', 'default', '-e', 'other', '--only', 'planner')
    call('exclude', '--all')
    before = installed(graph.root)
    call('install')
    assert installed(graph.root) == before, 'empty additive selection changed inventory'
    assert json.loads(call('tree', '--json').stdout) == []
    subprocess.run([binary, '--pixi', pixi, 'doctor', '--json'], capture_output=True, check=True)

with workspace() as graph:
    # A locked transitive dependency (math is only required by planner and
    # perception) can be put in the subset even though pixi.toml does not list it.
    call('exclude', '--all')
    call('insert', 'math')
    assert json.loads(call('show', '--json').stdout) == ['math']
    listed = json.loads(call('list', '--json').stdout)
    assert [(p['name'], p['in_subset'], p['is_explicit']) for p in listed] == [('math', True, False)]
    assert [(n['name'], n['in_subset']) for n in json.loads(call('tree', '--json').stdout)] == [('math', True)]
    call('install')
    assert installed(graph.root) == ['math']
    assert 'not part of this environment' in call('insert', 'no-such-package', expected=1).stderr
    call('reset')
    # The default subset is shared by all platforms: names that are not part of
    # this platform's environment are skipped with a warning, the rest is used.
    def with_default(*args, expected=0):
        graph.manifest.write_bytes(graph.before[0] + b'\n[tool.pixi-subset.environments.default]\ndefault-subset-packages = ["math", "only-on-another-platform"]\n')
        try:
            result = subprocess.run([binary, '--pixi', pixi, '-m', str(graph.manifest), *args], text=True, capture_output=True)
        finally:
            graph.manifest.write_bytes(graph.before[0])
        assert result.returncode == expected, (args, result.stdout, result.stderr)
        return result
    shown = with_default('show', '--json')
    assert json.loads(shown.stdout) == ['math'] and 'only-on-another-platform' in shown.stderr, shown
    listed = with_default('list', '--json')
    assert [p['name'] for p in json.loads(listed.stdout)] == ['math'] and 'skipping default subset packages' in listed.stderr
    # A stale name in the local subset is an error instead.
    (graph.root / '.pixi/subset.toml').write_text('version = 1\n[environments.default]\nsubset-packages = ["math", "gone"]\n')
    assert 'gone' in call('list', expected=1).stderr
    call('reset')

with workspace() as graph:
    source_graph(graph)
    call('exclude', '--all'); call('insert', 'planner')
    tree = json.loads(call('tree', '--json').stdout)
    assert tree[0]['name'] == 'planner'
    assert tree[0]['dependencies'][0]['name'] == 'math'

with workspace() as graph:
    pypi_graph(graph)
    call('exclude', '--all'); call('insert', 'demo')
    tree = json.loads(call('tree', '--json').stdout)
    assert tree[0]['name'] == 'demo'
    assert {node['name'] for node in tree[0]['dependencies']} == {'active'}

print('Real Pixi --only installation, changed subsets, locked list and graph views passed')
