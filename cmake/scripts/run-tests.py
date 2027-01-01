#!/usr/bin/env python3
"""CLANKERD_INTERNAL_TEST_FILTER, space separated test names, narrows a run.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

import run_cargo

ROOT = Path(__file__).resolve().parents[2]
END_TO_END = "clankerd-tests"
SUPERUSER = "superuser::"
RESULT = re.compile(r"test result: \w+\. (\d+) passed; (\d+) failed")
# Folders with no test to run here: compiled out, or only ignored tests.
NO_TESTS = {"clankerd_network_ipc"}
if sys.platform == "darwin":
    NO_TESTS |= {"clankerd_ffi", "clankerd_guestd", "clankerd_mcp", "libclankerd"}
elif json.loads(Path(os.environ["CKBUILD_CHANNELS_FILE"]).read_text())["selected"] == "stable":
    NO_TESTS.add("clankerd_ffi")


def output(*command):
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout


def build(cargo):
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


def run(crate, executable, arguments, programs, superuser=False):
    env = dict(os.environ, CARGO_MANIFEST_DIR=str(crate),
               CLANKERD_INTERNAL_TEST_BINARIES=json.dumps(programs))
    command = [executable, "-q", *arguments]
    if superuser:
        # Not `sudo -E`: sudo-rs ignores it. `env` sets the variables after sudo resets them.
        command = ["sudo", "env", *(f"{key}={value}" for key, value in env.items()), *command]
    ran = 0
    with subprocess.Popen(command, cwd=crate, env=env,
                          stdout=subprocess.PIPE, text=True, errors="replace") as process:
        for line in process.stdout:
            sys.stdout.write(line)
            result = RESULT.search(line)
            if result:
                ran += int(result[1]) + int(result[2])
    return process.returncode == 0, ran


def changed_crates(cargo):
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


def arguments(default, filters, superuser):
    names = [*(filters or default), *([] if superuser else ["--skip", SUPERUSER])]
    return [*names, "--nocapture"] if filters else names


def code(cargo, only_changed, superuser):
    selected = changed_crates(cargo) if only_changed else None
    tests, _, programs = build(cargo)
    filters = os.environ.get("CLANKERD_INTERNAL_TEST_FILTER", "").split()
    passed = [run(crate, executable, arguments([SUPERUSER] if superuser else [], filters, superuser),
                  programs, superuser)[0]
              for crate, executable in sorted(tests)
              if selected is None or crate.name in selected]
    if only_changed and selected is None:
        passed.append(subprocess.run(
            [sys.executable, "-u", "-m", "unittest", "discover", "-q", "-s", "cmake/tests",
             "-p", "test_*.py"], cwd=ROOT).returncode == 0)
    return all(passed)


def end_to_end(cargo, superuser):
    _, (crate, executable), programs = build(cargo)
    all_filters = os.environ.get("CLANKERD_INTERNAL_TEST_FILTER", "").split()
    failed, times, total = [], [], 0
    for path in sorted(path for path in (crate / "tests").iterdir() if path.is_dir()):
        folder = path.name
        if superuser and not (path / "superuser").is_dir():
            continue
        filters = [name for name in all_filters if name.startswith(f"{folder}::")]
        if all_filters and not filters:
            continue
        start = time.monotonic()
        passed, ran = run(crate, executable,
                          arguments([f"{folder}::{SUPERUSER if superuser else ''}"], filters, superuser),
                          programs, superuser)
        only_superuser = {child.name for child in path.iterdir()} <= {"mod.rs", "superuser"}
        if not passed or not ran and folder not in NO_TESTS and (superuser or not only_superuser):
            failed.append(folder)
        total += ran
        times.append(f"{folder}: {time.monotonic() - start:.1f} s, {ran} tests")
    print("\n".join(times))
    if failed:
        print("failed or ran no test: " + ", ".join(failed), file=sys.stderr)
    if not total:
        print("no end-to-end test ran; check CLANKERD_INTERNAL_TEST_FILTER", file=sys.stderr)
    return not failed and total > 0


def main(cargo, mode, *arguments):
    if mode == "code":
        return code(cargo, "--changed" in arguments, "--superuser" in arguments)
    if mode == "end-to-end":
        return end_to_end(cargo, "--superuser" in arguments)
    _, (crate, executable), programs = build(cargo)
    return run(crate, executable, arguments, programs)[0]


if __name__ == "__main__":
    sys.exit(not main(*sys.argv[1:]))
