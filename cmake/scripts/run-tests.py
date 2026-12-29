#!/usr/bin/env python3
"""Build every crate together, then run `cargo test` with the programs that build made."""
import json
import os
import subprocess
import sys

import run_cargo


def main(cargo, *arguments):
    build = [cargo, "build", "--locked", "--workspace", "--all-targets"]
    programs = {message["target"]["name"]: message["executable"]
                for message in run_cargo.build(build)
                if message["reason"] == "compiler-artifact" and message["executable"]
                and not message["profile"]["test"]}
    env = dict(os.environ, CLANKERD_INTERNAL_TEST_BINARIES=json.dumps(programs))
    return subprocess.run([cargo, "test", "--locked", "--workspace", *arguments], env=env).returncode


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
