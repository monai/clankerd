#!/usr/bin/env python3
"""Fail if a Roger Roger story file in swift/StoryWalk/stories is malformed.

Usage: check-stories.py <stories-dir>

Checks that each file parses, step ids are unique across all files, every op
is one the story walker implements, every CLI check has arguments and a
filter, a step's \"requires\" is fake or real (a real step may keep notProvable for the fake walk), and a real step uses only machines its story creates, and no file contains the administrator password. Quiet on success.
"""

import json
import os
import re
import sys
from pathlib import Path

STEP_OPS = {
    "press", "click", "type", "set", "key", "select", "menu", "drag", "sh", "cli", "admin", "screenshot",
    "pasteboard-clear", "exists", "gone", "enabled", "disabled", "value", "pasteboard", "rows", "terminal", "process",
    "quit-terminal", "text", "choose-folder", "save-file", "choose", "move", "relaunch", "defaults", "hold-lock", "release-lock",
}
# A machine named by a CLI call, a shell command or a hold-lock.
MACHINE_USE = re.compile(r"machine (?:start|stop|kill|inspect|rm)(?: -\S+)* ([\w.-]+)")
CREATED = re.compile(r"--name[ =]([\w.-]+)")
SETUP_OPS = STEP_OPS | {"templates", "defaults", "helper"}


def ops_of(block, key):
    value = block.get(key, [])
    return value if isinstance(value, list) else None


def all_ops(blocks):
    for block in blocks:
        for key in ("do", "expect"):
            yield from ops_of(block, key) or []


def machines_used(op):
    args = op.get("args")
    if op.get("op") == "cli" and isinstance(args, list):
        if args[:2] in (["machine", "create"], ["create"]):
            return set(), {args[i + 1] for i, a in enumerate(args[:-1]) if a == "--name"}
        if args[:1] == ["machine"] and len(args) > 2 and args[1] in ("start", "stop", "kill", "inspect", "rm"):
            return {a for a in args[2:] if not a.startswith("-")}, set()
    if op.get("op") == "hold-lock":
        return {op.get("machine")}, set()
    if op.get("op") == "select" and op.get("table") == "table.machines":
        return set(op.get("rows", [])), set()
    text = op.get("cmd", "")
    return set(MACHINE_USE.findall(text)), set(CREATED.findall(text)) if "machine create" in text else set()


def check_real_preconditions(path, story, step, problems):
    """A real walk runs only the real steps, so each machine such a step names must come from the story's setup or the step itself."""
    created = set()
    for op in story.get("setup", []):
        created |= machines_used(op)[1]
    ops = list(all_ops([step] + step.get("then", [])))
    for op in ops:
        created |= machines_used(op)[1]
    for op in ops:
        for name in sorted(machines_used(op)[0] - created):
            problems.append(f"{path.name}: {step['id']}: real step uses machine {name!r} that neither the story setup nor the step creates")


def check_file(path, seen, problems):
    try:
        story = json.loads(path.read_text())
    except json.JSONDecodeError as error:
        problems.append(f"{path.name}: not valid JSON: {error}")
        return
    text, password = path.read_text(), os.environ.get("STORYWALK_ADMIN_PASSWORD")
    if re.search(r'"password"\s*:', text, re.IGNORECASE) or password and password in text:
        problems.append(f"{path.name}: holds a password; pass it in STORYWALK_ADMIN_PASSWORD")
    for key in ("setup", "cleanup"):
        for op in story.get(key, []):
            if op.get("op") not in SETUP_OPS:
                problems.append(f"{path.name}: {key} has unknown op {op.get('op')!r}")
    steps = story.get("steps")
    if not isinstance(steps, list) or not steps:
        problems.append(f"{path.name}: no steps")
        return
    for step in steps:
        step_id = step.get("id")
        if not step_id or not step.get("title"):
            problems.append(f"{path.name}: a step lacks id or title")
            continue
        if step_id in seen:
            problems.append(f"{path.name}: step id {step_id} is also in {seen[step_id]}")
        seen[step_id] = path.name
        if step.get("requires") not in (None, "fake", "real"):
            problems.append(f"{path.name}: {step_id}: requires must be \"fake\" or \"real\"")
        if step.get("notProvable") and step.get("requires") != "real":
            continue
        if step.get("requires") == "real" and not (step.get("do") or step.get("expect")):
            problems.append(f"{path.name}: {step_id}: a real step has nothing to do or expect")
        if step.get("requires") == "real":
            check_real_preconditions(path, story, step, problems)
        for block in [step] + step.get("then", []):
            for key in ("do", "expect"):
                ops = ops_of(block, key)
                if ops is None:
                    problems.append(f"{path.name}: {step_id}: {key} is not a list")
                    continue
                for op in ops:
                    if op.get("op") not in STEP_OPS:
                        problems.append(f"{path.name}: {step_id}: unknown op {op.get('op')!r}")
        for check in step.get("cli", []):
            if not check.get("args") or "jq" not in check:
                problems.append(f"{path.name}: {step_id}: a CLI check needs args and jq")


def main(argv):
    if len(argv) != 2:
        print(f"usage: {argv[0]} <stories-dir>", file=sys.stderr)
        return 2
    problems = []
    seen = {}
    for path in sorted(Path(argv[1]).glob("*.json")):
        check_file(path, seen, problems)
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
