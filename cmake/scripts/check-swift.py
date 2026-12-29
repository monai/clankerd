#!/usr/bin/env python3
"""Fail if checked-in UniFFI Swift bindings differ from a fresh generation.

Usage: check-swift.py <generated-dir> <checked-in-swift-dir>

<generated-dir> is the flat `uniffi-bindgen generate --language swift`
output; <checked-in-swift-dir> is `swift/ClankerdFFI`. Only the six
generated files are compared; hand-written files (Streams.swift,
clankerd-ffi-smoke, Package.swift) are not generated. Prints each differing
file and exits 1 when any differ. Quiet on success.
"""

import difflib
import sys
from pathlib import Path

FILES = {
    "clankerd_ffi.swift": "Sources/ClankerdFFI/clankerd_ffi.swift",
    "clankerd_commands.swift": "Sources/ClankerdFFI/clankerd_commands.swift",
    "clankerd_ffiFFI.h": "Sources/ClankerdFFIFFI/include/clankerd_ffiFFI.h",
    "clankerd_ffiFFI.modulemap": "Sources/ClankerdFFIFFI/include/module.modulemap",
    "clankerd_commandsFFI.h": "Sources/ClankerdCommandsFFI/include/clankerd_commandsFFI.h",
    "clankerd_commandsFFI.modulemap": "Sources/ClankerdCommandsFFI/include/module.modulemap",
}


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(f"usage: {argv[0]} <generated-dir> <checked-in-swift-dir>", file=sys.stderr)
        return 2
    generated, checked_in = Path(argv[1]), Path(argv[2])
    differing = []
    for name, relative in FILES.items():
        left = generated / name
        right = checked_in / relative
        if not left.is_file() or not right.is_file() or left.read_bytes() != right.read_bytes():
            differing.append(relative)
            if left.is_file() and right.is_file():
                sys.stdout.writelines(difflib.unified_diff(
                    left.read_text(errors="replace").splitlines(keepends=True),
                    right.read_text(errors="replace").splitlines(keepends=True),
                    fromfile=f"{argv[1]}/{name}",
                    tofile=f"{argv[2]}/{relative}",
                ))
    if differing:
        print("generated Swift bindings differ:", file=sys.stderr)
        for name in differing:
            print(f"  {name}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
