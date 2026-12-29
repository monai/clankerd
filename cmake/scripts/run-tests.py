#!/usr/bin/env python3
"""Build every crate together, then run the code tests or the end-to-end tests.

CLANKERD_INTERNAL_TEST_FILTER, space separated test names, narrows a run.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import run_cargo

ROOT = Path(__file__).resolve().parents[2]
END_TO_END = "clankerd-tests"


def output(*command):
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout


def build(cargo):
    """Return the code test executables, the end-to-end one and the programs."""
    tests, end_to_end, programs = [], None, {}
    for message in run_cargo.build([cargo, "build", "--locked", "--workspace", "--all-targets"]):
        if message["reason"] != "compiler-artifact" or not message["executable"]:
            continue
        crate = Path(message["manifest_path"]).parent
        if not message["profile"]["test"]:
            programs[message["target"]["name"]] = message["executable"]
        elif crate.name == END_TO_END:
            if message["target"]["kind"] == ["test"]:
                end_to_end = (crate, message["executable"])
        else:
            tests.append((crate, message["executable"]))
    return tests, end_to_end, programs


def run(crate, executable, arguments, programs):
    env = dict(os.environ, CARGO_MANIFEST_DIR=str(crate),
               CLANKERD_INTERNAL_TEST_BINARIES=json.dumps(programs))
    return subprocess.run([executable, "-q", *arguments], cwd=crate, env=env).returncode == 0


def changed_crates(cargo):
    """The crates changed against main and their dependents; None means all of them."""
    base = output("git", "merge-base", "HEAD", "main").strip()
    files = (output("git", "diff", "--name-only", "--no-renames", base)
             + output("git", "ls-files", "--others", "--exclude-standard")).splitlines()
    if any(name.startswith("cmake/") or Path(name).name == "Cargo.toml" for name in files):
        return None
    changed = {Path(name).parts[1] for name in files if name.startswith("crates/")}
    metadata = json.loads(output(cargo, "metadata", "--format-version=1", "--locked"))
    folders = {package["id"]: Path(package["manifest_path"]).parent.name
               for package in metadata["packages"] if package["id"] in metadata["workspace_members"]}
    while True:
        dependents = {folders[node["id"]] for node in metadata["resolve"]["nodes"]
                      if node["id"] in folders
                      and any(folders.get(dependency) in changed for dependency in node["dependencies"])}
        if dependents <= changed:
            return changed
        changed |= dependents


def code(cargo, only_changed):
    selected = changed_crates(cargo) if only_changed else None
    tests, _, programs = build(cargo)
    filters = os.environ.get("CLANKERD_INTERNAL_TEST_FILTER", "").split()
    arguments = [*filters, "--nocapture"] if filters else []
    passed = [run(crate, executable, arguments, programs) for crate, executable in sorted(tests)
              if selected is None or crate.name in selected]
    if only_changed and selected is None:
        passed.append(subprocess.run(
            [sys.executable, "-u", "-m", "unittest", "discover", "-q", "-s", "cmake/tests",
             "-p", "test_*.py"], cwd=ROOT).returncode == 0)
    return all(passed)


def end_to_end(cargo):
    """Run one crate's folder at a time and print how long each took."""
    _, (crate, executable), programs = build(cargo)
    filters = os.environ.get("CLANKERD_INTERNAL_TEST_FILTER", "").split()
    failed, times = [], []
    for folder in sorted(path.name for path in (crate / "tests").iterdir() if path.is_dir()):
        arguments = [f"{folder}::"]
        if filters:
            arguments = [name for name in filters if name.startswith(f"{folder}::")]
            if not arguments:
                continue
            arguments.append("--nocapture")
        start = time.monotonic()
        if not run(crate, executable, arguments, programs):
            failed.append(folder)
        times.append(f"{folder}: {time.monotonic() - start:.1f} s")
    print("\n".join(times))
    if failed:
        print("failed: " + ", ".join(failed), file=sys.stderr)
    return not failed


def main(cargo, mode, *arguments):
    if mode == "code":
        return code(cargo, arguments == ("--changed",))
    if mode == "end-to-end":
        return end_to_end(cargo)
    # Named end-to-end tests, for host verification.
    _, (crate, executable), programs = build(cargo)
    return run(crate, executable, arguments, programs)


if __name__ == "__main__":
    sys.exit(not main(*sys.argv[1:]))
