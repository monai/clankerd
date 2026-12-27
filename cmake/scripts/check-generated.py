#!/usr/bin/env python3
"""Fail if the committed generated tree differs from a fresh regeneration.

Usage: check-generated.py <committed-dir> <regenerated-dir>

Prints each differing file (missing, extra, or different bytes) and
exits 1 when any differ. Quiet on success.
"""

import difflib
import sys
from pathlib import Path


def files_under(root: Path) -> dict[str, Path]:
    if not root.is_dir():
        return {}
    return {
        path.relative_to(root).as_posix(): path
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(f"usage: {argv[0]} <committed-dir> <regenerated-dir>", file=sys.stderr)
        return 2
    committed = files_under(Path(argv[1]))
    regenerated = files_under(Path(argv[2]))
    differing = []
    for name in sorted(set(committed) | set(regenerated)):
        left = committed.get(name)
        right = regenerated.get(name)
        if left is None or right is None or left.read_bytes() != right.read_bytes():
            differing.append(name)
            if left is not None and right is not None:
                diff = difflib.unified_diff(
                    left.read_text(errors="replace").splitlines(keepends=True),
                    right.read_text(errors="replace").splitlines(keepends=True),
                    fromfile=f"{argv[1]}/{name}",
                    tofile=f"{argv[2]}/{name}",
                )
                sys.stdout.writelines(diff)
    if differing:
        print("generated files differ:", file=sys.stderr)
        for name in differing:
            print(f"  {name}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
