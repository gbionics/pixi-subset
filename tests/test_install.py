# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Exercise install-as without compiling or installing into the user's PATH."""
import contextlib
import importlib.util
import io
import os
from pathlib import Path
import tempfile
import tomllib
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("install_script", Path(__file__).resolve().parents[1] / "scripts/install.py")
install = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(install)


class InstallTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.environment = patch.dict(os.environ, {}, clear=True)
        self.environment.start()
        self.addCleanup(self.environment.stop)
        self.platform = patch.object(install.platform, "system", return_value="Linux")
        self.platform.start()
        self.addCleanup(self.platform.stop)
        self.project = patch.object(install, "ROOT", self.root)
        self.project.start()
        self.addCleanup(self.project.stop)

    def binary(self, path):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"test executable")
        path.chmod(0o755)

    def invoke(self, *args):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            install.main(list(args))

    def test_release_without_cargo_environment_variables(self):
        self.binary(self.root / "target/release/pixi-subset")
        destination = self.root / "bin"
        self.invoke("pixi-subset-dev", "--dest", str(destination))
        output = destination / "pixi-subset-dev"
        self.assertEqual(output.read_bytes(), b"test executable")
        if os.name != "nt":
            self.assertTrue(output.stat().st_mode & 0o111)

    def test_absolute_target_directory_debug_and_target_triple(self):
        target = self.root / "custom-target"
        os.environ.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_TARGET="aarch64-unknown-linux-gnu")
        self.binary(target / "aarch64-unknown-linux-gnu/debug/pixi-subset")
        self.invoke("pixi-subset-dev", "--debug", "--dest", str(self.root / "bin"))
        self.assertTrue((self.root / "bin/pixi-subset-dev").is_file())

    def test_relative_target_directory_is_relative_to_project(self):
        os.environ["CARGO_TARGET_DIR"] = "build-output"
        self.binary(self.root / "build-output/release/pixi-subset")
        self.invoke("pixi-subset", "--dest", str(self.root / "bin"))
        self.assertTrue((self.root / "bin/pixi-subset").is_file())

    def test_pixi_home_default_destination(self):
        os.environ["PIXI_HOME"] = str(self.root / "pixi-home")
        self.binary(self.root / "target/release/pixi-subset")
        with patch.object(install.Path, "home", side_effect=RuntimeError("home unavailable")):
            self.invoke("pixi-subset")
        self.assertTrue((self.root / "pixi-home/bin/pixi-subset").is_file())

    def test_home_default_destination(self):
        self.binary(self.root / "target/release/pixi-subset")
        with patch.object(install.Path, "home", return_value=self.root):
            self.invoke("pixi-subset")
        self.assertTrue((self.root / ".pixi/bin/pixi-subset").is_file())

    def test_windows_suffix_is_added_once(self):
        with patch.object(install.platform, "system", return_value="Windows"):
            self.binary(self.root / "target/release/pixi-subset.exe")
            for name in ("pixi-subset-dev", "pixi-subset-dev.exe"):
                self.invoke(name, "--dest", str(self.root / "bin"))
            self.assertTrue((self.root / "bin/pixi-subset-dev.exe").is_file())
            self.assertFalse((self.root / "bin/pixi-subset-dev.exe.exe").exists())

    def test_missing_binary_fails_without_creating_destination(self):
        with self.assertRaises(SystemExit) as result:
            self.invoke("pixi-subset", "--dest", str(self.root / "bin"))
        self.assertEqual(result.exception.code, 2)
        self.assertFalse((self.root / "bin").exists())

    def test_name_cannot_escape_destination(self):
        self.binary(self.root / "target/release/pixi-subset")
        for name in ("", "../outside", "a/b", "a\\b", ".", ".."):
            with self.assertRaises(SystemExit):
                self.invoke(name, "--dest", str(self.root / "bin"))
        self.assertFalse((self.root / "bin").exists())

    def test_pixi_tasks_build_before_copying(self):
        manifest = tomllib.loads((Path(__file__).resolve().parents[1] / "pixi.toml").read_text())
        tasks = manifest["tasks"]
        self.assertEqual(tasks["install-as"]["depends-on"], ["build"])
        self.assertEqual(tasks["install-as"]["cmd"], "python scripts/install.py")
        self.assertEqual(tasks["install-debug-as"]["depends-on"], ["build-debug"])
        self.assertIn("--debug", tasks["install-debug-as"]["cmd"])
        self.assertIn("--release", tasks["build"])
        self.assertNotIn("--release", tasks["build-debug"])


if __name__ == "__main__":
    unittest.main()
