#!/usr/bin/env python3
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
END_TO_END = ROOT / "crates/clankerd-tests/tests"
STARTS = re.compile(r"\b(Command::new|TcpListener|TcpStream|UdpSocket|libc::fork|posix_spawn)\b")
ALLOWED = {("crates/clankerd-guestd/src/power.rs",
            "adopted_orphans_are_reaped_while_owned_children_keep_their_status")}
SUPERUSER_CHECK = re.compile(r"\b(is_root|require_root)\b|\bget_?e?uid\(\)\s*[!=]=\s*0")
SUPERUSER_MODULE = re.compile(r"^(\s*)(?:pub(?:\(\w+\))? )?mod superuser\s*\{")
CFG_TEST = re.compile(r"^(\s*)#\[cfg\((test\b|all\(test\b)")


def test_code(path):
    lines = path.read_text().splitlines()
    index = 0
    while index < len(lines):
        match = CFG_TEST.match(lines[index])
        index += 1
        if not match:
            continue
        indent = match[1]
        while lines[index].strip().startswith("#["):
            index += 1
        declaration = lines[index].strip()
        module = re.match(r"(?:pub(?:\(\w+\))? )?mod (\w+);", declaration)
        if module:
            parent = path.parent if path.stem in ("lib", "main", "mod") else path.with_suffix("")
            file = parent / f"{module[1]}.rs"
            file = file if file.exists() else parent / module[1] / "mod.rs"
            for number, line in enumerate(file.read_text().splitlines(), 1):
                yield file, number, line
            continue
        one_line = declaration.endswith((";", "}"))
        while index < len(lines):
            line = lines[index]
            index += 1
            yield path, index, line
            if one_line or line.startswith(indent + "}"):
                break


def failures():
    for folder in sorted(ROOT.glob("crates/*/tests")):
        if folder != END_TO_END:
            yield (f"{folder.relative_to(ROOT)}: move code tests into the crate's src/ and "
                   "end-to-end tests to crates/clankerd-tests/tests/<crate>/")
    crates = {path.name.replace("-", "_") for path in (ROOT / "crates").iterdir()}
    for folder in sorted(path for path in END_TO_END.glob("*") if path.is_dir()):
        if folder.name not in crates:
            yield f"{folder.relative_to(ROOT)}: no crate has this name; name the folder after one"
    for source in sorted(END_TO_END.glob("**/*.rs")):
        if "superuser" in source.relative_to(END_TO_END).parts:
            continue
        for number, line in enumerate(source.read_text().splitlines(), 1):
            if SUPERUSER_CHECK.search(line.split("//")[0]):
                yield (f"{source.relative_to(ROOT)}:{number}: a test outside a superuser folder "
                       "checks for superuser access; move it into a superuser folder")
    for source in sorted(ROOT.glob("crates/*/src/**/*.rs")):
        if source.is_relative_to(ROOT / "crates/test-support"):
            continue
        function = None
        superuser_end = None
        for file, number, line in test_code(source):
            name = str(file.relative_to(ROOT))
            in_superuser_file = "superuser" in (*file.parts, file.stem)
            if superuser_end is None and (opened := SUPERUSER_MODULE.match(line)):
                superuser_end = opened[1] + "}"
            elif superuser_end is not None and line.startswith(superuser_end):
                superuser_end = None
            elif (superuser_end is None and not in_superuser_file
                  and SUPERUSER_CHECK.search(line.split("//")[0])):
                yield (f"{name}:{number}: a code test outside `mod superuser` checks for "
                       "superuser access; move it into `mod tests::superuser`")
            declared = re.match(r"\s*(?:async )?fn (\w+)", line)
            if declared:
                function = declared[1]
            if (name, function) not in ALLOWED and STARTS.search(line.split("//")[0]):
                yield (f"{name}:{number}: a code test starts a process or opens a network "
                       "connection; move it to crates/clankerd-tests/tests/")


if __name__ == "__main__":
    found = list(failures())
    print("\n".join(found), file=sys.stderr, end="\n" if found else "")
    sys.exit(bool(found))
