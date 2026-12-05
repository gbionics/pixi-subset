# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""A proposed-capability protocol test double, NOT an implementation of Pixi."""
import json
import os
from pathlib import Path
import sys
import tomllib

verb, *args = sys.argv[1:]
with open(os.environ['FAKE_PIXI_LOG'], 'a', encoding='utf-8') as log:
    log.write(json.dumps([verb, *args]) + '\n')
if '--help' in args or '-h' in args:
    print('''Usage: pixi COMMAND [OPTIONS]
  -h, --help
  -e, --environment <ENV>
  -m, --manifest-path <PATH>
  -w, --workspace <NAME>
  -s, --script <PATH>
  -n, --dry-run
      --config-file <PATH>
      --no-config
      --frozen
      --locked
      --no-install
      --as-is
      --future-option <VALUE>
      --offline[=<BOOL>]
''')
    if os.environ.get('FAKE_PIXI_CAPABILITIES', '1') == '1':
        print('''      --subset-file <PATH>
      --no-prune
      --prune
      --installed
''')
elif verb == 'info':
    root = Path(os.environ['FAKE_PIXI_WORKSPACE'])
    print(json.dumps({'project_info': {'manifest_path': str(root / 'pixi.toml')},
                      'environments_info': [
                          {'name': name, 'dependencies': roots, 'pypi_dependencies': ['Py_Pkg']}
                          for name, roots in [('default', ['planner', 'perception']), ('dev', ['gui'])]]}))
else:
    if '--subset-file' in args:
        path = Path(args[args.index('--subset-file') + 1])
        snapshot = tomllib.loads(path.read_text())
        assert snapshot['version'] == 1
        Path(os.environ['FAKE_PIXI_SNAPSHOT']).write_text(json.dumps(snapshot))
        # The snapshot is readable by a child, and the selection lock is released.
        if os.name != 'nt':
            import fcntl
            with open(path.parent / 'subset.lock', 'a') as lock:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    if verb == 'list':
        print('[]')
    else:
        print('fake native output')
    sys.exit(int(os.environ.get('FAKE_PIXI_EXIT', '0')))
