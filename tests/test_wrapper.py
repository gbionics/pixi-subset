# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Subprocess tests of raw forwarding and the PROPOSED upstream CLI contract.

These mocks establish wrapper behavior, not support in released Pixi versions.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'target/debug' / ('pixi-subset.exe' if os.name == 'nt' else 'pixi-subset')

@unittest.skipUnless(BINARY.is_file(), 'build-debug is required before wrapper integration tests')
class WrapperTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.launchers = tempfile.TemporaryDirectory()
        cls.pixi = Path(cls.launchers.name) / ('pixi.exe' if os.name == 'nt' else 'pixi')
        subprocess.run(['rustc', str(ROOT / 'tests/fixtures/fake-pixi.rs'), '-o', str(cls.pixi)], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.launchers.cleanup()

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.root = Path(self.directory.name)
        (self.root / 'pixi.toml').write_text('workspace marker')
        self.env = os.environ.copy()
        for name in ('PIXI_ENVIRONMENT_NAME', 'PIXI_NO_INSTALL', 'PIXI_FROZEN', 'PIXI_LOCKED'):
            self.env.pop(name, None)
        self.env.update(FAKE_PIXI_PYTHON=sys.executable,
                        FAKE_PIXI_SCRIPT=str(ROOT / 'tests/fixtures/fake_pixi.py'),
                        FAKE_PIXI_LOG=str(self.root / 'log'),
                        FAKE_PIXI_WORKSPACE=str(self.root),
                        FAKE_PIXI_SNAPSHOT=str(self.root / 'snapshot'))

    def tearDown(self):
        self.directory.cleanup()

    def call(self, *args, expected=0):
        result = subprocess.run([str(BINARY), '--pixi', str(self.pixi), *args], env=self.env,
                                capture_output=True, text=True, cwd=self.root)
        self.assertEqual(result.returncode, expected, (result.stdout, result.stderr))
        return result

    def calls(self):
        return [json.loads(line) for line in (self.root / 'log').read_text().splitlines()]

    def test_selection_snapshot_and_prune_are_delegated(self):
        self.call('exclude', '--all')
        self.call('include', 'planner')
        self.call('exclude', '-e', 'dev', '--all')
        state = (self.root / '.pixi/subset.toml').read_bytes()
        self.call('install', '--future-option', 'two words', '-e', 'default', '-e', 'dev')
        call = self.calls()[-1]
        self.assertEqual(call[0], 'install')
        self.assertIn('--no-prune', call)
        self.assertIn('--frozen', call)
        self.assertEqual(call[-6:], ['--future-option', 'two words', '-e', 'default', '-e', 'dev'])
        snapshot = json.loads((self.root / 'snapshot').read_text())
        self.assertEqual(snapshot['environments']['default']['packages'], ['planner'])
        self.assertEqual(snapshot['environments']['dev']['packages'], [])
        self.assertEqual(state, (self.root / '.pixi/subset.toml').read_bytes())
        self.assertFalse(list((self.root / '.pixi').glob('subset-effective-*')))
        self.call('install', '--prune')
        self.assertIn('--prune', self.calls()[-1])
        self.assertNotIn('--no-prune', self.calls()[-1])

    def test_every_wrapped_verb_uses_the_external_executable(self):
        for verb in ('install', 'run', 'shell', 'shell-hook', 'list', 'tree'):
            with self.subTest(verb=verb):
                args = ['echo', '--prune', '--other'] if verb == 'run' else []
                self.call(verb, '--future-option=unicode-λ', *args)
                call = self.calls()[-1]
                self.assertEqual(call[0], verb)
                self.assertIn('--future-option=unicode-λ', call)
                if verb == 'list':
                    self.assertIn('--installed', call)
                    self.assertNotIn('--subset-file', call)
                else:
                    self.assertIn('--subset-file', call)
                if verb == 'run':
                    self.assertEqual(call[-3:], args)
                    self.assertIn('--no-prune', call)

    def test_missing_capabilities_fail_before_info_or_installation(self):
        self.env['FAKE_PIXI_CAPABILITIES'] = '0'
        result = self.call('install', expected=1)
        self.assertIn('--subset-file', result.stderr)
        self.assertIn('--no-prune', result.stderr)
        self.assertEqual(self.calls(), [['install', '--help']])
        self.assertFalse((self.root / '.pixi').exists())
        self.call('install', '--prune', expected=1)
        self.assertEqual(self.calls()[-1], ['install', '--help'])

    def test_noninstalling_and_script_calls_do_not_load_selection(self):
        self.env['FAKE_PIXI_CAPABILITIES'] = '0'
        for args in [('run', '--no-install', 'echo', '--prune'),
                     ('run', '--dry-run', 'hello'), ('shell', '--as-is'),
                     ('shell-hook', '--no-install'), ('run',),
                     ('run', '--script', 'my script.py', '--future-option')]:
            with self.subTest(args=args):
                self.call(*args)
                call = self.calls()[-1]
                self.assertNotEqual(call[0], 'info')
                self.assertNotIn('--subset-file', call)
                if '--script' in args:
                    self.assertEqual(call, list(args))
        self.assertFalse((self.root / '.pixi').exists())

    def test_failure_status_and_snapshot_cleanup(self):
        self.env['FAKE_PIXI_EXIT'] = '7'
        self.call('run', 'echo', expected=7)
        self.assertFalse(list((self.root / '.pixi').glob('subset-effective-*')))

    def test_doctor_reports_the_proposed_contract(self):
        rows = json.loads(self.call('doctor', '--json').stdout)
        self.assertTrue(all(not row['missing'] for row in rows))
        self.env['FAKE_PIXI_CAPABILITIES'] = '0'
        rows = json.loads(self.call('doctor', '--json', expected=1).stdout)
        self.assertEqual(rows[0]['missing'], ['--subset-file', '--no-prune', '--prune'])
        self.assertEqual(rows[4]['missing'], ['--installed'])
        self.assertFalse((self.root / '.pixi').exists())

    def test_nonmaterializing_flags_are_forwarded(self):
        self.call('list', '--prune')
        self.assertIn('--prune', self.calls()[-1])
        self.call('tree', '--no-install')
        self.assertEqual(self.calls()[-1].count('--no-install'), 1)
        self.call('install', '--no-prune')
        self.assertEqual(self.calls()[-1].count('--no-prune'), 1)

    def test_target_platform_metadata_is_required(self):
        result = self.call('install', '--platform', 'other-target', expected=1)
        self.assertIn('lacks --platform', result.stderr)
        self.assertEqual(self.calls()[-1], ['info', '--help'])
        self.assertFalse((self.root / '.pixi').exists())

    def test_native_help_is_not_a_pinned_inventory(self):
        self.call('install', '--help')
        self.assertEqual(self.calls()[-1], ['install', '--help'])
        self.assertFalse((self.root / '.pixi').exists())

    def test_no_install_and_lock_environment_variables(self):
        self.env['FAKE_PIXI_CAPABILITIES'] = '0'
        self.env['PIXI_NO_INSTALL'] = 'true'
        self.env['PIXI_LOCKED'] = 'true'
        self.call('run', 'echo')
        self.assertIn('--no-install', self.calls()[-1])
        self.assertNotIn('--frozen', self.calls()[-1])
        self.assertFalse((self.root / '.pixi').exists())

    def test_install_never_bypasses_selection_due_to_no_install_environment(self):
        self.env['FAKE_PIXI_CAPABILITIES'] = '0'
        self.env['PIXI_NO_INSTALL'] = 'true'
        self.call('install', expected=1)
        self.assertEqual(self.calls(), [['install', '--help']])

    def test_management_defaults_snapshot_and_stale_roots(self):
        self.call('exclude', '--all')
        self.call('include', 'planner')
        self.assertEqual(json.loads(self.call('show', '--json').stdout), ['planner'])
        self.call('include', 'typo', expected=1)
        self.call('include', '--all')
        self.assertEqual(json.loads(self.call('show', '--json').stdout), ['perception', 'planner', 'py-pkg'])
        (self.root / 'pixi-subset.toml').write_text('version = 1\n[environments.default]\npackages = ["planner"]\n')
        self.call('reset')
        self.assertEqual(json.loads(self.call('show', '--json').stdout), ['planner'])

if __name__ == '__main__':
    unittest.main()
