#!/usr/bin/env python3
"""Offline integration test with tiny, real conda packages; no solver/channel access.

Usage: python tests/smoke.py /absolute/path/to/pixi-subset /absolute/path/to/pixi
"""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

def executable(value):
    resolved = shutil.which(value)
    if resolved is None:
        raise SystemExit(f"executable not found: {value}")
    return str(Path(resolved).resolve())

binary, pixi = map(executable, sys.argv[1:3])

with tempfile.TemporaryDirectory(prefix="pixi-subset-test-") as directory:
    root = Path(directory)
    channel = root / "channel" / "noarch"
    channel.mkdir(parents=True)
    graph = {"planner": ["math"], "perception": ["math"], "math": [], "gui": ["graphics"], "graphics": []}
    records = []
    for name, deps in {**graph, "outsider": []}.items():
        archive = channel / f"{name}-1.0-0.tar.bz2"
        payload_path = f"share/subset-test/{name}.txt"
        index = dict(name=name, version="1.0", build="0", build_number=0,
                     subdir="noarch", noarch="generic", depends=deps)
        files = {"info/index.json": json.dumps(index).encode(),
                 "info/files": (payload_path + "\n").encode(),
                 payload_path: name.encode()}
        with tarfile.open(archive, "w:bz2") as package:
            for path, data in files.items():
                entry = tarfile.TarInfo(path)
                entry.size = len(data)
                entry.mode = 0o644
                package.addfile(entry, io.BytesIO(data))
        records.append(dict(conda=archive.as_uri(), name=name, version="1.0", build="0",
                            build_number=0, subdir="noarch", noarch="generic", depends=deps,
                            sha256=hashlib.sha256(archive.read_bytes()).hexdigest()))
    outsider = records.pop()
    platform = "win-64" if os.name == "nt" else ("osx-arm64" if sys.platform == "darwin" and os.uname().machine == "arm64" else "osx-64" if sys.platform == "darwin" else "linux-64")
    manifest = root / "pixi.toml"
    manifest.write_text(f'''[workspace]
name = "subset-integration"
channels = []
platforms = ["{platform}"]
[dependencies]
planner = "*"
perception = "*"
gui = "*"
[environments]
other = []
[tasks]
hello = "echo subset-task"
cross = {{ depends-on = [{{ task = "hello", environment = "other" }}] }}
''')
    # JSON is a YAML subset and is accepted by rattler_lock.
    lock = dict(version=7, platforms=[dict(name=platform, **{"virtual-packages": []})],
                environments={name: dict(channels=[], packages={platform: [dict(conda=r["conda"]) for r in records]}) for name in ("default", "other")},
                packages=records)
    lockfile = root / "pixi.lock"
    lockfile.write_text(json.dumps(lock))
    before = (manifest.read_bytes(), lockfile.read_bytes())

    def command(*args, expected=0):
        result = subprocess.run([binary, *(["-vvv"] if os.environ.get("SUBSET_TEST_VERBOSE") else []), "--pixi", pixi, "--manifest-path", str(manifest), *args], text=True, capture_output=True)
        if os.environ.get("SUBSET_TEST_VERBOSE"):
            print(args, result.stdout, result.stderr, file=sys.stderr)
        assert result.returncode == expected, (args, result.returncode, result.stdout, result.stderr)
        assert (manifest.read_bytes(), lockfile.read_bytes()) == before, "workspace files changed"
        return result.stdout

    def installed():
        return {p["name"] for p in json.loads(command("list", "--json"))}

    command("exclude", "--all")
    command("install")
    assert installed() == set()
    assert command("shell-hook", "--shell", "bash").strip()
    command("include", "planner", "perception")
    assert json.loads(command("show", "--json")) == ["perception", "planner"]
    assert installed() == set(), "selection commands installed packages"
    tree = command("tree")
    assert "planner" in tree and "math" in tree and "gui" not in tree
    command("install", "--only", "planner")
    assert installed() == {"planner", "math"}
    assert json.loads(command("show", "--json")) == ["perception", "planner"]
    command("install")
    assert installed() == {"planner", "perception", "math"}
    assert command("list", "--fields", "name,version", "--sort-by", "kind", "^planner$").strip() == "planner\t1.0"
    assert {p["name"] for p in json.loads(command("list", "--json-pretty", "-x"))} == {"planner", "perception"}
    assert {n["name"] for n in json.loads(command("tree", "--json"))} == {"planner", "perception"}
    reverse = json.loads(command("tree", "--json", "--invert", "^math$"))
    assert reverse[0]["name"] == "math"
    command("install", "--skip", "perception", "--prune")
    assert installed() == {"planner", "math"}
    command("install")
    prefix = root / ".pixi" / "envs" / "default"
    user_file = prefix / "user-built-file.txt"
    user_file.write_text("keep me")
    command("include", "gui")
    assert "gui" not in installed(), "include installed packages"
    assert "subset-task" in command("run", "--no-install", "--offline=false", "--color=never", "--no-progress", "hello")
    assert "gui" not in installed(), "--no-install changed the prefix"
    command("run", "--dry-run", "hello")
    assert "gui" not in installed(), "--dry-run installed the subset"
    assert "subset-task" in command("run", "hello")
    assert installed() == set(graph), installed()
    # Install a package outside the current workspace lock. It must also be
    # retained by default, rather than cleaned up as an extraneous package.
    changed_manifest = manifest.read_text().replace('[dependencies]', '[dependencies]\noutsider = "*"')
    manifest.write_text(changed_manifest)
    lock["packages"].append(outsider)
    lock["environments"]["default"]["packages"][platform].append(dict(conda=outsider["conda"]))
    lockfile.write_text(json.dumps(lock))
    result = subprocess.run([pixi, "install", "--frozen", "--manifest-path", str(manifest)], text=True, capture_output=True)
    assert result.returncode == 0, result.stderr
    manifest.write_bytes(before[0])
    lockfile.write_bytes(before[1])
    assert installed() == set(graph) | {"outsider"}
    command("exclude", "gui", "perception")
    command("install")
    assert installed() == set(graph) | {"outsider"}, "default install pruned packages"
    command("install", "--prune")
    assert installed() == {"planner", "math"}
    assert user_file.read_text() == "keep me", "pruning deleted an unmanaged file"
    assert command("shell-hook", "--shell", "bash").strip()
    command("--environment", "other", "exclude", "--all")
    command("--environment", "other", "include", "planner")
    assert "subset-task" in command("run", "cross")
    assert {p["name"] for p in json.loads(command("--environment", "other", "list", "--json"))} == {"planner", "math"}
    assert json.loads(command("show", "--json")) == ["planner"]
    command("install", "-e", "default", "-e", "other", "--only", "planner")
    command("install", "--all", "--skip-with-deps", "gui")
    reverse = json.loads(command("tree", "--json", "--invert", "^math$"))
    assert {n["name"] for n in reverse[0]["required_by"]} == {"planner"}
    command("exclude", "--all")
    command("install")
    assert installed() == {"planner", "math"}, "empty default install pruned packages"
    command("install", "--prune")
    assert installed() == set(), "empty --prune did not empty the prefix"
    assert user_file.read_text() == "keep me"
    defaults = root / "pixi-subset.toml"
    defaults.write_text('version = 1\n[environments.default]\npackages = ["planner"]\n')
    command("reset")
    assert json.loads(command("show", "--json")) == ["planner"]
    defaults.unlink()
    command("reset")
    assert set(json.loads(command("show", "--json"))) == {"planner", "perception", "gui"}
    command("install")
    assert installed() == set(graph), installed()
    if os.name != "nt":
        command("run", "--executable", "sh", "-c", "exit 7", expected=7)
    # A regular Pixi command still installs the full environment into the same prefix.
    command("exclude", "--all")
    command("install", "--prune")
    result = subprocess.run([pixi, "install", "--frozen", "--manifest-path", str(manifest)], text=True, capture_output=True)
    assert result.returncode == 0, result.stderr
    assert installed() == set(graph), installed()
    assert (manifest.read_bytes(), lockfile.read_bytes()) == before
    print("Offline integration smoke test passed")
