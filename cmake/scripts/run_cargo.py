#!/usr/bin/env python3
"""Run a Cargo build or clippy, then delete the debug units no latest run produced."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

UNIT = re.compile(r"-([0-9a-f]{16})(?=\.|/|$)")
LIMIT = 3 * 10**9


def run(command):
    """Run `command` (cargo, subcommand, arguments) and return its JSON messages."""
    at = command.index("--") if "--" in command else len(command)
    command = command[:at] + ["--message-format=json-render-diagnostics"] + command[at:]
    process = subprocess.run(command, stdout=subprocess.PIPE, text=True)
    if process.returncode:
        sys.exit(process.returncode)
    return [json.loads(line) for line in process.stdout.splitlines() if line.startswith("{")]


def units(messages, debug):
    paths = []
    for message in messages:
        paths += message.get("filenames", [])
        paths += [message[key] for key in ("executable", "out_dir") if message.get(key)]
    inodes = {entry.inode(): entry.name
              for folder in ("deps", "examples") if (debug / folder).is_dir()
              for entry in os.scandir(debug / folder) if UNIT.search(entry.name)}
    found = set()
    for path in paths:
        if Path(path).is_relative_to(debug):
            name = str(Path(path).relative_to(debug))
            if not UNIT.search(name):
                name = inodes.get(os.stat(path).st_ino, name)
            found.update(UNIT.findall(name))
    return found


def debug_folder():
    return Path(os.environ["CARGO_TARGET_DIR"]).resolve() / "debug"


def delete_stale(debug):
    records = debug / ".ckbuild-units"
    if not records.is_dir():
        return
    kept = {unit for record in records.iterdir() for unit in record.read_text().split()}
    for folder in ("deps", "examples", ".fingerprint", "build"):
        for entry in os.scandir(debug / folder) if (debug / folder).is_dir() else ():
            match = UNIT.search(entry.name)
            if match and match[1] not in kept:
                if entry.is_dir(follow_symlinks=False):
                    shutil.rmtree(entry.path)
                else:
                    os.unlink(entry.path)


def build(command):
    """`run`, followed by the cleanup."""
    messages = run(command)
    debug = debug_folder()
    records = debug / ".ckbuild-units"
    records.mkdir(exist_ok=True)
    (records / command[1]).write_text("\n".join(sorted(units(messages, debug))))
    delete_stale(debug)
    return messages


def copies(debug):
    crates = {path.name for path in (Path(__file__).resolve().parents[2] / "crates").iterdir()}
    found = {}
    for fingerprint in (debug / ".fingerprint").glob("*"):
        match = UNIT.search(fingerprint.name)
        if not match or fingerprint.name[:match.start()] not in crates:
            continue
        for unit in fingerprint.iterdir():
            kind, _, target = unit.name.partition("-")
            stem = f"{target.replace('-', '_')}-{match[1]}"
            output = {"lib": f"lib{stem}.rlib", "bin": stem}.get(kind)
            # A check or clippy unit has the same fingerprint name but no such output.
            if output and not unit.suffix and (debug / "deps" / output).exists():
                found.setdefault((kind, target), []).append(output)
    return found


def check_one_copy():
    debug = debug_folder()
    failed = False
    for (kind, target), outputs in sorted(copies(debug).items()):
        if len(outputs) > 1:
            failed = True
            print(f"{kind} {target} has {len(outputs)} compiled copies in {debug / 'deps'}: build "
                  "every crate together, with --workspace and the same flags", file=sys.stderr)
    if failed:
        # Or a copy another command left would fail every later lint too.
        delete_stale(debug)
    sys.exit(failed)


def size(folder):
    seen = {}
    for root, _, files in os.walk(folder):
        for name in files:
            stat = os.lstat(os.path.join(root, name))
            seen[stat.st_ino] = stat.st_blocks * 512
    return sum(seen.values())


def warn_if_large():
    folder = os.environ["CARGO_TARGET_DIR"]
    used = size(folder)
    if used > LIMIT:
        print(f"warning: {folder} is {used / 10**9:.1f} GB, over {LIMIT / 10**9:.0f} GB; "
              "delete it to start over", file=sys.stderr)


if __name__ == "__main__":
    if sys.argv[1] == "--check-one-copy":
        check_one_copy()
    elif sys.argv[1] == "--warn-if-large":
        warn_if_large()
    else:
        build(sys.argv[1:])
