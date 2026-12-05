#!/usr/bin/env python3
# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Real installed-Pixi checks: discovery, state, native help, and fail-closed gaps.

This does NOT claim native subset installation works on Pixi 0.86.
"""
import json
from pathlib import Path
import shutil
import subprocess
import sys
from conda_fixture import installed, workspace


def executable(value):
    result = shutil.which(value)
    if result is None:
        raise SystemExit(f'executable not found: {value}')
    return str(Path(result).resolve())

binary, pixi = map(executable, sys.argv[1:3])
with workspace() as graph:
    def call(*args, expected=0):
        result = subprocess.run([binary, '--pixi', pixi, '--manifest-path', str(graph.manifest), *args],
                                text=True, capture_output=True)
        assert result.returncode == expected, (args, result.stdout, result.stderr)
        assert (graph.manifest.read_bytes(), graph.lockfile.read_bytes()) == graph.before
        return result

    call('exclude', '--all')
    call('include', 'planner', 'perception')
    assert json.loads(call('show', '--json').stdout) == ['perception', 'planner']
    call('exclude', '-e', 'other', '--all')
    assert json.loads(call('show', '-e', 'other', '--json').stdout) == []
    call('exclude', 'perception')
    assert json.loads(call('show', '--json').stdout) == ['planner']
    assert installed(graph.root) == []
    before_state = (graph.root / '.pixi/subset.toml').read_bytes()
    requirements = {'install': ['subset-file', 'no-prune'], 'run': ['subset-file', 'no-prune'],
                    'shell': ['subset-file', 'no-prune'], 'shell-hook': ['subset-file', 'no-prune'],
                    'list': ['installed'], 'tree': ['subset-file']}
    for verb, needed in requirements.items():
        native = subprocess.run([pixi, verb, '--help'], text=True, capture_output=True, check=True)
        assert call(verb, '--help').stdout == native.stdout
        if any(f'--{option}' not in native.stdout for option in needed):
            args = ['hello'] if verb == 'run' else []
            failed = call(verb, *args, expected=1)
            assert 'lacks native subset capabilities' in failed.stderr, failed.stderr
            assert installed(graph.root) == []
    assert before_state == (graph.root / '.pixi/subset.toml').read_bytes()
    assert not list((graph.root / '.pixi').glob('subset-effective-*'))
    # Native dry-run output/status are preserved, without installing anything.
    args = ['run', '--as-is', '--frozen', '--manifest-path', str(graph.manifest), '--dry-run', 'hello']
    native = subprocess.run([pixi, *args], text=True, capture_output=True)
    forwarded = call('run', '--dry-run', 'hello', expected=native.returncode)
    assert forwarded.stdout == native.stdout
    assert installed(graph.root) == []
    call('reset')
    assert set(json.loads(call('show', '--json').stdout)) == {'planner', 'perception', 'gui'}
    print('Real Pixi discovery/selection/forwarding and unsupported-operation checks passed')
