# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Subprocess tests of non-installing raw forwarding and selection management.
Real installation/guard behavior is tested against Pixi by smoke.py.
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
        # Bare rustc ignores Cargo's linker setting; the Pixi environment provides
        # its compiler only through CARGO_TARGET_<TRIPLE>_LINKER, without a `cc`.
        linker = next((value for key, value in os.environ.items()
                       if key.startswith('CARGO_TARGET_') and key.endswith('_LINKER')), None)
        flags = ['-C', f'linker={linker}'] if linker and not shutil.which('cc') else []
        subprocess.run(['rustc', *flags, str(ROOT / 'tests/fixtures/fake-pixi.rs'), '-o', str(cls.pixi)], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.launchers.cleanup()

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.root = Path(self.directory.name)
        (self.root / 'pixi.toml').write_text('[workspace]\nname = "demo"\n')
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
        if expected is not None:
            self.assertEqual(result.returncode, expected, (result.stdout, result.stderr))
        return result

    def calls(self):
        return [json.loads(line) for line in (self.root / 'log').read_text().splitlines()]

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

    def test_failure_status(self):
        self.env['FAKE_PIXI_EXIT'] = '7'
        self.call('run', '--no-install', 'echo', expected=7)
        self.assertFalse((self.root / '.pixi').exists())

    def test_doctor_checks_the_actual_only_interface(self):
        report = json.loads(self.call('doctor', '--json').stdout)
        self.assertTrue(report['install_only'])
        self.assertEqual(self.calls()[-1], ['install', '--help'])

    def test_source_and_pypi_are_delegated_not_rejected_by_type(self):
        from conda_fixture import workspace, source_graph, pypi_graph
        native = str(ROOT / '.pixi/envs/default' / ('Library/bin/pixi.exe' if os.name == 'nt' else 'bin/pixi'))
        native = shutil.which('pixi') or native
        for prepare, package in [(source_graph, 'planner'), (pypi_graph, 'demo')]:
            with workspace() as graph, self.subTest(package=package):
                prepare(graph)
                metadata = subprocess.check_output([native, 'info', '--json', '-m', str(graph.manifest)], text=True)
                (graph.root / 'metadata.json').write_text(metadata)
                tree = subprocess.check_output([native, 'tree', '--json', '--no-install', '--frozen', '-m', str(graph.manifest)], text=True)
                (graph.root / 'tree.json').write_text(tree)
                self.env['FAKE_PIXI_METADATA'] = str(graph.root / 'metadata.json')
                self.env['FAKE_PIXI_TREE_JSON'] = str(graph.root / 'tree.json')
                self.env['FAKE_PIXI_INSTALL_EXIT'] = '7'
                self.call('exclude', '--all'); self.call('insert', package)
                self.call('install', expected=7)
                installation = self.calls()[-1]
                self.assertEqual(installation[0], 'install')
                self.assertIn('--only', installation)
                self.assertIn(package, installation)
                self.assertNotIn('--subset-file', installation)
                only = [installation[i + 1] for i, arg in enumerate(installation) if arg == '--only']
                # Native --only <pypi package> installs python without python's
                # own dependencies, so python must be named as a root as well.
                self.assertEqual('python' in only, package == 'demo', only)
                # This verifies delegation only, not a real source/PyPI build.

    def test_color_is_accepted_before_subset_commands(self):
        self.call('--color', 'always', 'exclude', '--all')
        self.assertEqual(json.loads(self.call('--color=never', 'show', '--json').stdout), [])
        self.assertIn('install_only', json.loads(self.call('--color', 'always', 'doctor', '--json').stdout))

    def test_only_true_sets_native_boolean_variables(self):
        # PIXI_NO_INSTALL=1 is not a set flag (native Pixi rejects it), so the
        # wrapper must not treat it as a request to skip installation.
        self.env['PIXI_NO_INSTALL'] = '1'
        self.call('exclude', '--all'); self.call('insert', 'planner')
        self.call('run', 'echo', 'hi', expected=None)
        self.assertNotEqual(self.calls()[-1][:2], ['run', '--no-install'])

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

    def test_management_defaults_snapshot_and_stale_roots(self):
        self.call('exclude', '--all')
        self.call('insert', 'planner')
        self.assertEqual(json.loads(self.call('show', '--json').stdout), ['planner'])
        self.call('insert', 'typo', expected=1)
        self.call('insert', '--all')
        self.assertEqual(json.loads(self.call('show', '--json').stdout), ['perception', 'planner', 'py-pkg'])
        with (self.root / 'pixi.toml').open('a') as manifest:
            manifest.write('[tool.pixi-subset.environments.default]\ndefault-subset-packages = ["planner"]\n')
        self.call('reset')
        self.assertEqual(json.loads(self.call('show', '--json').stdout), ['planner'])

if __name__ == '__main__':
    unittest.main()
