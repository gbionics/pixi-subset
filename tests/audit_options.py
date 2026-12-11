#!/usr/bin/env python3
# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Audit the currently installed Pixi, without a pinned CLI inventory."""
import argparse
import re
import subprocess

VERBS = ('install', 'run', 'shell', 'shell-hook', 'list', 'tree')


def options(output):
    return set(re.findall(r'^ {2,8}(?:-[A-Za-z], +)?(--[a-z][a-z0-9-]*)', output, re.MULTILINE))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pixi')
    parser.add_argument('subset')
    args = parser.parse_args()
    for verb in VERBS:
        native = subprocess.run([args.pixi, verb, '--help'], capture_output=True, text=True, check=True)
        wrapper = subprocess.run([args.subset, '--pixi', args.pixi, verb, '--help'], capture_output=True, text=True, check=True)
        if verb in ('list', 'tree'):
            # Only the highlight legend differs: it describes the subset too.
            assert 'explicitly in the subset' in wrapper.stdout.replace('\n', ' '), f'{verb}: subset highlight legend missing'
            assert wrapper.stdout.splitlines()[-5:] == native.stdout.splitlines()[-5:], f'{verb}: native help was not forwarded'
        else:
            assert wrapper.stdout == native.stdout, f'{verb}: native help was not forwarded verbatim'
        assert options(native.stdout) == options(wrapper.stdout), verb
        print(f'{verb}: all {len(options(native.stdout))} advertised options delegated')
    print('Help/option forwarding passed; native installation is separately verified')
