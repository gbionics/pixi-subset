#!/usr/bin/env python3
# Copyright (c) 2026 Generative Bionics S.R.L.
# SPDX-License-Identifier: BSD-3-Clause
"""Compare advertised long options with the pinned Pixi CLI; name coverage only.

Usage: python tests/audit_options.py /path/to/pixi /path/to/pixi-subset
For a complete behavioral assessment, see docs/cli-compatibility.md.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess

VERBS = ("install", "run", "shell", "shell-hook", "list", "tree")


def options(executable, *arguments):
    result = subprocess.run([executable, *arguments, "--help"], text=True, capture_output=True, check=True)
    # Only option-definition lines, not mentions in prose or examples.
    output = re.sub(r"\x1b\[[0-9;]*m", "", result.stdout)
    return sorted(set(re.findall(r"^ {2,6}(?:-[A-Za-z], +)?(--[a-z][a-z0-9-]*)", output, re.MULTILINE)))


def audit(pixi, subset):
    root_options = set(options(subset))
    report = {}
    for verb in VERBS:
        upstream = set(options(pixi, verb))
        local_options = set(options(subset, verb))
        accepted = root_options | local_options
        report[verb] = {
            "pixi_options": sorted(upstream),
            "subset_options": sorted(local_options),
            "name_matches": sorted(upstream & accepted),
            "not_advertised": sorted(upstream - accepted),
            "root_only_matches": sorted((upstream & root_options) - local_options),
            "note": "Name matches do not establish semantic parity; root-only options must precede the verb.",
        }
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pixi")
    parser.add_argument("subset")
    parser.add_argument("--check", type=Path, help="Fail if the option inventory differs from this JSON fixture")
    args = parser.parse_args()
    report = audit(args.pixi, args.subset)
    if args.check is not None:
        missing = {verb: data["not_advertised"] for verb, data in report.items() if data["not_advertised"]}
        if missing:
            parser.exit(1, f"Missing native CLI options: {missing}\n")
        if report != json.loads(args.check.read_text()):
            parser.exit(1, "CLI option inventory changed; review and update the compatibility audit\n")
        print("CLI option inventory matches")
    else:
        print(json.dumps(report, indent=2))
