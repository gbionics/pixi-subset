# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Native CLI test double for forwarding and postcondition tests."""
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
      --only <PACKAGE>
      --skip <PACKAGE>
      --skip-with-deps <PACKAGE>
  -a, --all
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
elif verb == 'info' and os.environ.get('FAKE_PIXI_METADATA'):
    print(Path(os.environ['FAKE_PIXI_METADATA']).read_text())
elif verb == 'tree' and os.environ.get('FAKE_PIXI_TREE_JSON'):
    print(Path(os.environ['FAKE_PIXI_TREE_JSON']).read_text())
elif verb == 'info':
    root = Path(os.environ['FAKE_PIXI_WORKSPACE'])
    print(json.dumps({'project_info': {'manifest_path': str(root / 'pixi.toml')},
                      'environments_info': [
                          {'name': name, 'dependencies': roots, 'pypi_dependencies': ['Py_Pkg']}
                          for name, roots in [('default', ['planner', 'perception']), ('dev', ['gui'])]]}))
else:
    if verb == 'list':
        print('[]')
    else:
        print('fake native output')
    sys.exit(int(os.environ.get('FAKE_PIXI_INSTALL_EXIT', os.environ.get('FAKE_PIXI_EXIT', '0')) if verb == 'install' else os.environ.get('FAKE_PIXI_EXIT', '0')))
