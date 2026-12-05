#!/usr/bin/env python3
# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Copy an already built binary under a chosen name, following Pixi's install-as."""

import argparse
import os
from pathlib import Path
import platform
import shutil

ROOT = Path(__file__).resolve().parent.parent


def executable_name(name: str) -> str:
    if platform.system() == "Windows" and not name.lower().endswith(".exe"):
        return name + ".exe"
    return name


def main(argv=None) -> None:
    parser = argparse.ArgumentParser(description="Install a built pixi-subset under a chosen name")
    parser.add_argument("name", help="Executable name, for example pixi-subset or pixi-subset-dev")
    parser.add_argument("--dest", type=Path, help="Destination directory (default: PIXI_HOME/bin or ~/.pixi/bin)")
    parser.add_argument("--debug", action="store_true", help="Install the debug build instead of release")
    args = parser.parse_args(argv)
    # A name must be a filename; --dest supplies the directory explicitly.
    if not args.name or args.name in (".", "..") or any(char in args.name for char in ("/", "\\")):
        parser.error("name must be a filename; use --dest for the destination directory")
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    if not target.is_absolute():
        target = ROOT / target
    if build_target := os.environ.get("CARGO_BUILD_TARGET"):
        target /= build_target
    source = target / ("debug" if args.debug else "release") / executable_name("pixi-subset")
    pixi_home = os.environ.get("PIXI_HOME")
    destination_dir = args.dest if args.dest is not None else (Path(pixi_home) if pixi_home else Path.home() / ".pixi") / "bin"
    destination = destination_dir.expanduser() / executable_name(args.name)
    if not source.is_file():
        parser.error(f"built executable not found: {source}; run the matching build task first")
    destination.parent.mkdir(parents=True, exist_ok=True)
    try:
        shutil.copy2(source, destination)
    except (OSError, shutil.Error) as error:
        parser.exit(1, f"cannot install executable: {error}\n")
    print(f"Installed {destination}")


if __name__ == "__main__":
    main()
