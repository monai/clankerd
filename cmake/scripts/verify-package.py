#!/usr/bin/env python3
"""Check both channels' headless release archives and bundle payloads, quietly on success.

Usage: verify-package.py --source-dir DIR --channel stable|dev
    --release-dir DIR --bundle-dir DIR
    --other-channel stable|dev --other-release-dir DIR --other-bundle-dir DIR

Builds the other channel's release and bundle payload, extracts both
archives into one prefix, and checks the ticket-07 acceptance list:
asset names, checksums, the checked-in expected listing, disjoint
channels, fake and real hypervisor lookup (including through a
/usr/local/bin symlink), signatures, entitlements, rpaths, README, a
bad signing identity, and `notarize` without credentials. It then
checks the ticket-08 bundle payloads the same way: the checked-in
expected listing, guest environment and plist, bundle rpaths and
signatures, fake and real hypervisor lookup (including through a
/usr/local/bin symlink), and stable archive/bundle sharing one state.
On failure it prints
`FAIL <check>: expected …, got …` for each failed check and exits 1.
Only what it created (a temp prefix and the /usr/local/bin links) is
removed.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

CHANNELS = {
    "stable": {
        "directory": "clankerd",
        "cli": "vmctl",
        "mcp": "clankerd-mcp",
        "signing_prefix": "io.clankerd.",
        "helper_label": "io.clankerd.network",
        "bundle": "Roger Roger.app",
    },
    "dev": {
        "directory": "clankerd-dev",
        "cli": "vmctl-dev",
        "mcp": "clankerd-mcp-dev",
        "signing_prefix": "io.clankerd.dev.",
        "helper_label": "io.clankerd.network.dev",
        "bundle": "Roger Roger Dev.app",
    },
}


def app_bundle_name(channel: str) -> str:
    return CHANNELS[channel]["bundle"]


def bundle_file_listing(app: Path) -> list[str]:
    # Same shape as the ticket's `find ... -type f -not -path
    # '*/guest-management-environment/*' | sort`, relative to the bundle.
    contents = app / "Contents"
    listing = []
    for path in sorted(contents.rglob("*")):
        if not path.is_file() or "guest-management-environment" in path.parts:
            continue
        listing.append(path.relative_to(app).as_posix())
    return sorted(listing)

NOTARIZE_VARS = (
    "CLANKERD_NOTARIZE_APPLE_ID",
    "CLANKERD_NOTARIZE_TEAM_ID",
    "CLANKERD_NOTARIZE_APP_PASSWORD",
)


def workspace_version(source: Path) -> str:
    text = (source / "Cargo.toml").read_text()
    match = re.search(r"\[workspace\.package\][^\[]*?^version = \"([^\"]+)\"", text, re.S | re.M)
    if not match:
        raise RuntimeError("workspace version not found in Cargo.toml")
    return match.group(1)


def commit_sha(source: Path) -> str:
    result = subprocess.run(
        ["git", "-C", str(source), "rev-parse", "--short", "HEAD"],
        capture_output=True, text=True,
    )
    if result.returncode == 0 and result.stdout.strip():
        return result.stdout.strip()
    # The VM work copy is not a git checkout; its sync recipe records HEAD.
    return (source / ".synced-from").read_text().strip()


def asset_base(channel: str, source: Path) -> str:
    version = workspace_version(source)
    if channel == "stable":
        return f"clankerd-{version}-aarch64-apple-darwin"
    return f"clankerd-dev-{version}-g{commit_sha(source)}-aarch64-apple-darwin"


def expected_asset_names(base: str) -> set[str]:
    return {f"{base}.tar.gz", f"{base}.tar.gz.sha256", "sha256.sum"}


def substitute_expected(template: str, channel: str) -> str:
    info = CHANNELS[channel]
    return (
        template.replace("__DIR__", info["directory"])
        .replace("__CLI__", info["cli"])
        .replace("__MCP__", info["mcp"])
        .replace("__LABEL__", info["helper_label"])
    )


def file_only(entries: list[str]) -> list[str]:
    # The top-directory entry strips to ""; it is not a file either.
    return [entry for entry in entries if entry and not entry.endswith("/")]


def macho_identifier(name: str) -> str:
    if name.endswith(".dylib"):
        stem = name[: -len(".dylib")]
        stem = re.sub(r"(\.\d+)+$", "", stem)
        return stem
    return name


def parse_sha256_sum(text: str) -> list[tuple[str, str]]:
    parsed = []
    for line in text.splitlines():
        if not line.strip():
            continue
        digest, _, filename = line.partition("  ")
        parsed.append((digest.strip(), filename.strip()))
    return parsed


def sha256_of(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(command, *, cwd=None, env=None, timeout=300):
    return subprocess.run(
        command, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout
    )


def tar_listing(archive: Path) -> list[str]:
    result = run(["tar", "-tzf", str(archive)], timeout=120)
    if result.returncode != 0:
        raise RuntimeError(f"tar -tzf {archive}: {result.stderr}")
    stripped = []
    for entry in result.stdout.splitlines():
        parts = entry.split("/", 1)
        stripped.append(parts[1] if len(parts) == 2 else parts[0])
    return sorted(stripped)


def input_version(source: Path, name: str) -> str:
    match = re.search(
        rf"set\({name}_VERSION \"([^\"]+)\"\)",
        (source / "cmake" / "Inputs.cmake").read_text(),
    )
    if not match:
        raise RuntimeError(f"{name}_VERSION pin missing")
    return match.group(1)


def sudo_env(args, env):
    # sudo drops custom variables, so forward the CLANKERD_* ones explicitly.
    forward = [f"{k}={v}" for k, v in env.items() if k.startswith("CLANKERD_")]
    password = os.environ.get("CLANKERD_INTERNAL_VM_PASSWORD")
    if password:
        return subprocess.run(
            ["sudo", "-S", "env", *forward, *args], input=password + "\n",
            capture_output=True, text=True, timeout=300, env=env,
        )
    return run(["sudo", "-n", "env", *forward, *args], env=env, timeout=300)


def check_helper(prefix, info, base_env, fake_env, fail):
    """Dev helper install/status/reinstall/in-use/uninstall, as root via sudo."""
    import json as _json
    cli = str(prefix / f"bin/{info['cli']}")
    helper_file = Path("/Library/PrivilegedHelperTools/clankerd-network-dev")
    plist = Path("/Library/LaunchDaemons/io.clankerd.network.dev.plist")
    label = "system/io.clankerd.network.dev"

    def status_json():
        result = run([cli, "helper", "status", "--output", "json"], env=base_env, timeout=60)
        if result.returncode != 0:
            fail("helper-status", "status exits 0", f"exit {result.returncode}: {result.stdout} {result.stderr}")
            return None
        try:
            return _json.loads(result.stdout)
        except ValueError:
            fail("helper-status-json", "status prints one JSON object", result.stdout[:400])
            return None

    as_user = run([cli, "helper", "install"], env=base_env, timeout=60)
    if as_user.returncode == 0 or "sudo" not in as_user.stdout + as_user.stderr:
        fail("helper-install-non-root", "non-root install fails mentioning sudo",
             f"exit {as_user.returncode}: {as_user.stdout} {as_user.stderr}")
    installed = sudo_env([cli, "helper", "install"], base_env)
    if installed.returncode != 0:
        fail("helper-install", "root install exits 0", f"exit {installed.returncode}: {installed.stdout} {installed.stderr}")
    if not helper_file.is_file():
        fail("helper-installed-file", "clankerd-network-dev in /Library/PrivilegedHelperTools", "missing")
    elif (helper_file.stat().st_uid, helper_file.stat().st_gid) != (0, 0):
        fail("helper-installed-owner", "helper owned by root:wheel",
             f"uid={helper_file.stat().st_uid} gid={helper_file.stat().st_gid}")
    if not plist.is_file():
        fail("helper-installed-plist", "io.clankerd.network.dev.plist in /Library/LaunchDaemons", "missing")
    else:
        extracted = run(["plutil", "-extract", "AssociatedBundleIdentifiers", "json", "-o", "-", str(plist)], timeout=60)
        if extracted.returncode != 0 or extracted.stdout.strip() != '["io.clankerd.rogerroger.dev"]':
            fail("helper-plist-bundle", 'AssociatedBundleIdentifiers ["io.clankerd.rogerroger.dev"]',
                 f"exit {extracted.returncode}: {extracted.stdout} {extracted.stderr}")
    if run(["launchctl", "print", label], timeout=60).returncode != 0:
        fail("helper-registered", f"launchctl print {label} exits 0", "non-zero")
    status = status_json()
    if status is not None and (
        set(status) != {"installed", "running", "installed_version", "version", "matches"}
        or status.get("installed") is not True or status.get("matches") is not True
        or status.get("installed_version") != status.get("version")
    ):
        fail("helper-status", "installed and matches true, versions equal, exactly five fields", repr(status))
    # Reinstall replaces the installed helper and still matches.
    again = sudo_env([cli, "helper", "install"], base_env)
    if again.returncode != 0:
        fail("helper-reinstall", "second install exits 0", f"exit {again.returncode}: {again.stdout} {again.stderr}")
    status = status_json()
    if status is not None and (status.get("installed") is not True or status.get("matches") is not True):
        fail("helper-reinstall-status", "status still installed and matches after reinstall", repr(status))
    # In use: a running fake machine on the default network refuses install.
    name = "ck-helper-in-use"
    run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
    try:
        started = run([cli, "machine", "run", "--detach", "--name", name, "alpine:3.20", "sleep", "600"], env=fake_env, timeout=600)
        if started.returncode != 0:
            fail("helper-in-use-start", "fake detached run exits 0", f"exit {started.returncode}: {started.stdout} {started.stderr}")
        else:
            refused = sudo_env([cli, "helper", "install"], fake_env)
            if refused.returncode == 0 or name not in refused.stdout + refused.stderr:
                fail("helper-in-use", f"install refused naming {name}", f"exit {refused.returncode}: {refused.stdout} {refused.stderr}")
    finally:
        run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
    # Foreign identifier: a copied prefix re-signed as com.example.evil
    # must be rejected by the helper (no Hypervisor.framework), and the
    # helper log must name that identifier and a pid.
    foreign_prefix = prefix.parent / "pfx-foreign"
    shutil.rmtree(foreign_prefix, ignore_errors=True)
    try:
        shutil.copytree(prefix, foreign_prefix, symlinks=True)
        foreign_cli = str(foreign_prefix / f"bin/{info['cli']}")
        signed = run(["codesign", "-f", "-s", "-", "-i", "com.example.evil",
                      "--options", "runtime", foreign_cli], timeout=120)
        if signed.returncode != 0:
            fail("helper-foreign-sign", "codesign com.example.evil exits 0",
                 f"exit {signed.returncode}: {signed.stdout} {signed.stderr}")
        else:
            real_env = {k: v for k, v in base_env.items()
                        if k != "CLANKERD_INTERNAL_HYPERVISOR"}
            # A cold isolated state fails at population, before any helper
            # contact, so create under the fake hypervisor first, then
            # start: a real start reaches the helper via prepare_device.
            name = "ck-helper-foreign"
            run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
            try:
                created = run([cli, "machine", "create", "--name", name,
                               "alpine:3.20", "true"], env=fake_env, timeout=600)
                if created.returncode != 0:
                    fail("helper-foreign-create", "fake create exits 0",
                         f"exit {created.returncode}: {created.stdout} {created.stderr}")
                warm = run([cli, "machine", "start", name], env=real_env, timeout=300)
                if warm.returncode == 0 or "Hypervisor.framework" not in warm.stdout + warm.stderr:
                    fail("helper-foreign-warmup", "good prefix reaches Hypervisor.framework",
                         f"exit {warm.returncode}: {(warm.stdout + warm.stderr)[-400:]}")
                sudo_run("truncate", "-s", "0", "/var/log/clankerd-network-dev.log")
                foreign = run([foreign_cli, "machine", "start", name],
                              env=real_env, timeout=30)
                output = foreign.stdout + foreign.stderr
                if foreign.returncode == 0 or "Hypervisor.framework" in output:
                    fail("helper-foreign-rejected",
                         "foreign identifier fails without Hypervisor.framework",
                         f"exit {foreign.returncode}: {output[-400:]}")
                elif not any(word in output for word in ("refused", "did not answer", "unavailable")):
                    fail("helper-foreign-rejected",
                         "foreign identifier fails saying the helper refused or did not answer",
                         f"exit {foreign.returncode}: {output[-400:]}")
            except subprocess.TimeoutExpired:
                fail("helper-foreign-rejected", "foreign identifier fails within 30 s", "timed out")
            log = Path("/var/log/clankerd-network-dev.log")
            log_text = log.read_text(errors="replace") if log.is_file() else ""
            if not re.search(r"pid \d+.*com\.example\.evil|com\.example\.evil.*pid \d+", log_text):
                fail("helper-foreign-log", "helper log has pid and com.example.evil", log_text[-400:])
    finally:
        shutil.rmtree(foreign_prefix, ignore_errors=True)
    removed = sudo_env([cli, "helper", "uninstall"], base_env)
    if removed.returncode != 0:
        fail("helper-uninstall", "root uninstall exits 0", f"exit {removed.returncode}: {removed.stdout} {removed.stderr}")
    if run(["launchctl", "print", label], timeout=60).returncode == 0:
        fail("helper-uninstalled", f"launchctl print {label} fails after uninstall", "exit 0")
    if helper_file.exists() or plist.exists():
        fail("helper-uninstalled-files", "helper file and plist removed", f"file={helper_file.exists()} plist={plist.exists()}")
    status = status_json()
    if status is not None and status.get("installed") is not False:
        fail("helper-uninstalled-status", "status installed false after uninstall", repr(status))


def sudo_run(*args):
    password = os.environ.get("CLANKERD_INTERNAL_VM_PASSWORD")
    if password:
        return subprocess.run(
            ["sudo", "-S", *args], input=password + "\n",
            capture_output=True, text=True, timeout=60,
        )
    return run(["sudo", "-n", *args], timeout=60)


def make_local_link(link: Path, target: Path, fail) -> bool:
    try:
        link.parent.mkdir(parents=True, exist_ok=True)
        link.unlink(missing_ok=True)
        link.symlink_to(target)
    except (PermissionError, FileNotFoundError):
        sudo_run("mkdir", "-p", str(link.parent))
        created = sudo_run("ln", "-sfn", str(target), str(link))
        if created.returncode != 0:
            fail("symlink", f"/usr/local/bin/{link.name} created",
                 created.stderr or created.stdout)
            return False
    return True


def remove_local_link(link: Path, target: Path):
    try:
        if link.is_symlink() and os.readlink(link) == str(target):
            link.unlink()
    except PermissionError:
        sudo_run("rm", "-f", str(link))


def check_macho(path: Path, info, want_rpath, fail):
    if not path.is_file():
        fail("macho-present", f"{path} present", "missing")
        return
    header = path.read_bytes()[:4]
    if header not in (b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe",
                      b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca"):
        fail("macho-present", f"{path} is Mach-O", f"header {header!r}")
        return
    verified = run(["codesign", "--verify", "--strict", str(path)])
    if verified.returncode != 0:
        fail("codesign-verify", f"{path} verifies strictly", verified.stderr.strip())
    detail = run(["codesign", "-dv", str(path)])
    expected_id = f"{info['signing_prefix']}{macho_identifier(path.name)}"
    if "flags=0x10002(adhoc,runtime)" not in detail.stderr:
        fail("codesign-flags", f"{path} flags=0x10002(adhoc,runtime)",
             detail.stderr.strip())
    if f"Identifier={expected_id}" not in detail.stderr:
        fail("codesign-identifier", f"{path} Identifier={expected_id}",
             detail.stderr.strip())
    entitlements = run(["codesign", "-d", "--entitlements", "-", str(path)])
    has_hypervisor = "com.apple.security.hypervisor" in (entitlements.stdout + entitlements.stderr)
    if ("clankerd-vmspawn" in path.name) != has_hypervisor:
        fail("entitlements", "hypervisor only on clankerd-vmspawn",
             f"{path}: hypervisor={has_hypervisor}")
    load_commands = run(["otool", "-l", str(path)]).stdout
    if want_rpath is not None and want_rpath not in load_commands:
        fail("rpath", f"{path} has LC_RPATH {want_rpath}", "rpath missing")
    linked = run(["otool", "-L", str(path)]).stdout + load_commands
    if "/opt/homebrew" in linked:
        fail("no-homebrew", f"{path} without Homebrew paths", "found /opt/homebrew")


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-dir", type=Path, required=True)
    parser.add_argument("--channel", choices=CHANNELS, required=True)
    parser.add_argument("--release-dir", type=Path, required=True)
    parser.add_argument("--bundle-dir", type=Path, required=True)
    parser.add_argument("--other-channel", choices=CHANNELS, required=True)
    parser.add_argument("--other-release-dir", type=Path, required=True)
    parser.add_argument("--other-bundle-dir", type=Path, required=True)
    args = parser.parse_args(argv)
    source = args.source_dir
    failures: list[str] = []

    def fail(check, expected, got):
        failures.append(f"FAIL {check}: expected {expected}, got {got}")

    channels = {
        args.channel: args.release_dir,
        args.other_channel: args.other_release_dir,
    }
    bundles = {
        args.channel: args.bundle_dir,
        args.other_channel: args.other_bundle_dir,
    }
    # Build the other channel first; this channel's `release` and
    # `bundle-payload` are dependencies of the verify-package target itself.
    for target in ("release", "bundle-payload"):
        built = run(
            ["cmake", "--build", "--preset", args.other_channel, "--target", target],
            cwd=source, timeout=1800,
        )
        if built.returncode != 0:
            fail(f"build-other-{target}", f"exit 0 for preset {args.other_channel}",
                 f"exit {built.returncode}: {built.stdout[-500:]} {built.stderr[-500:]}")

    template = (source / "cmake" / "expected-release.txt").read_text()
    bundle_template = (source / "cmake" / "expected-bundle.txt").read_text()
    bases = {channel: asset_base(channel, source) for channel in channels}
    listings = {}
    for channel, release_dir in channels.items():
        base = bases[channel]
        actual = set(os.listdir(release_dir)) if release_dir.is_dir() else set()
        if actual != expected_asset_names(base):
            fail("release-listing", f"{sorted(expected_asset_names(base))}",
                 f"{sorted(actual)} in {release_dir}")
            continue
        # Checksums, as a user would run them.
        shasum = run(["shasum", "-a", "256", "-c", "sha256.sum"], cwd=release_dir)
        if shasum.returncode != 0 or "OK" not in shasum.stdout:
            fail("sha256-sum", "shasum -c sha256.sum OK for every asset",
                 f"exit {shasum.returncode}: {shasum.stdout} {shasum.stderr}")
        for digest, name in parse_sha256_sum(
            (release_dir / "sha256.sum").read_text()
        ):
            if not (release_dir / name).is_file() or sha256_of(release_dir / name) != digest:
                fail("sha256-sum-entry", f"{name} hashes to {digest}",
                     f"{name} missing or hash mismatch")
        sidecar = (release_dir / f"{base}.tar.gz.sha256").read_text()
        if parse_sha256_sum(sidecar) != [
            (sha256_of(release_dir / f"{base}.tar.gz"), f"{base}.tar.gz")
        ]:
            fail("sha256-sidecar", f".sha256 for {base}.tar.gz matches the archive",
                 repr(sidecar))
        try:
            listing = tar_listing(release_dir / f"{base}.tar.gz")
        except RuntimeError as error:
            fail("tar-listing", "readable archive", str(error))
            continue
        listings[channel] = listing
        expected = sorted(substitute_expected(template, channel).splitlines())
        if listing != expected:
            missing = sorted(set(expected) - set(listing))[:5]
            extra = sorted(set(listing) - set(expected))[:5]
            fail("tar-listing", f"expected list ({len(expected)} entries)",
                 f"{len(listing)} entries, missing {missing}, extra {extra}")
        if any("._" in entry for entry in listing):
            fail("tar-xattrs", "no AppleDouble (._*) entries",
                 f"{[e for e in listing if '._' in e][:3]}")

    # Both archives extract into one prefix with nothing shared.
    created_links = []
    with tempfile.TemporaryDirectory(prefix="ck-verify-") as temp:
        root = Path(temp)
        prefix = root / "pfx"
        prefix.mkdir()
        for channel, release_dir in channels.items():
            if channel not in listings:
                continue
            extracted = run(
                ["tar", "-xzf", str(release_dir / f"{bases[channel]}.tar.gz"),
                 "--strip-components=1", "-C", str(prefix)],
                timeout=300,
            )
            if extracted.returncode != 0:
                fail("extract", f"exit 0 for {channel}", extracted.stderr)
        shared = set(file_only(listings.get(args.channel, []))) & set(
            file_only(listings.get(args.other_channel, []))
        )
        if shared:
            fail("disjoint-channels", "no file shared by both archives", sorted(shared)[:5])
        for channel in channels:
            info = CHANNELS[channel]
            for entry in file_only(listings.get(channel, [])):
                if not (prefix / entry).exists() and not (prefix / entry).is_symlink():
                    fail("extracted-prefix", f"{entry} present after both extracts", "missing")
                    break
            # Mach-O signatures and rpaths, from the extracted tree. The
            # dylibs carry no archive rpath: libkrun dlopens libkrunfw
            # through the executable's archive rpath.
            for relative, want in [
                (f"bin/{info['cli']}", f"@executable_path/../lib/{info['directory']}"),
                (f"bin/{info['mcp']}", f"@executable_path/../lib/{info['directory']}"),
                (f"libexec/{info['directory']}/clankerd-vmspawn", f"@executable_path/../../lib/{info['directory']}"),
                (f"libexec/{info['directory']}/clankerd-network", f"@executable_path/../../lib/{info['directory']}"),
                (f"lib/{info['directory']}/libkrun.1.dylib", None),
                (f"lib/{info['directory']}/libkrunfw.5.dylib", None),
            ]:
                check_macho(prefix / relative, info, want, fail)
            readme_path = prefix / f"share/doc/{info['directory']}/README.md"
            readme = readme_path.read_text() if readme_path.is_file() else ""
            if not any(line.startswith("Library validation:") for line in readme.splitlines()):
                fail("readme-library-validation", "a `Library validation:` line",
                     "missing from README")
            if "Signing: ad hoc." not in readme:
                fail("readme-ad-hoc", "a line stating the signing is ad hoc",
                     "missing from README")
            if "accepts any program signed with a clankerd identifier" not in readme:
                fail("readme-ad-hoc-identifier",
                     "ad hoc line saying the helper accepts any program signed with a clankerd identifier",
                     "missing from README")
            if f"libkrun {input_version(source, 'libkrun')}" not in readme:
                fail("readme-libkrun-version", "libkrun version in README", "missing")
            if f"libkrunfw {input_version(source, 'libkrunfw')}" not in readme:
                fail("readme-libkrunfw-version", "libkrunfw version in README", "missing")

            # Fake hypervisor run, then real hypervisor lookup, each with
            # isolated state so only the layout is under test.
            state = root / f"state-{channel}"
            runtime = root / f"run-{channel}"
            cache = root / "cache"
            base_env = {
                **os.environ,
                "CLANKERD_STATE_DIR": str(state),
                "CLANKERD_RUNTIME_DIR": str(runtime),
                "CLANKERD_CACHE_DIR": str(cache),
            }
            for var in ("CLANKERD_INTERNAL_VMSPAWN", "CLANKERD_INTERNAL_VMSPAWN_LOCAL",
                        "CLANKERD_INTERNAL_LOCAL_GUESTD"):
                base_env.pop(var, None)
            fake_env = {**base_env, "CLANKERD_INTERNAL_HYPERVISOR": "fake"}
            fake = run(
                [str(prefix / f"bin/{info['cli']}"), "machine", "run", "alpine:3.20",
                 "sh", "-c", "echo ok"],
                env=fake_env, timeout=600,
            )
            if fake.returncode != 0 or fake.stdout.strip() != "ok":
                fail("fake-run", "fake run prints ok and exits 0",
                     f"exit {fake.returncode}: {fake.stdout} {fake.stderr}")
            real_env = {k: v for k, v in base_env.items()
                        if k != "CLANKERD_INTERNAL_HYPERVISOR"}
            real = run(
                [str(prefix / f"bin/{info['cli']}"), "machine", "run", "--network", "none",
                 "alpine:3.20", "true"],
                env=real_env, timeout=300,
            )
            check_real(channel, info, real, fail)
            # Through a /usr/local/bin symlink, as a user would place it.
            # /usr/local/bin is root-owned, so fall back to sudo: without
            # -n a password is needed, which the caller may supply as
            # CLANKERD_INTERNAL_VM_PASSWORD (never stored in the repo).
            link = Path("/usr/local/bin") / info["cli"]
            target = prefix / f"bin/{info['cli']}"
            if channel == "dev":
                check_helper(prefix, info, base_env, fake_env, fail)
            if not make_local_link(link, target, fail):
                continue
            created_links.append((link, target))
            via_link = run(
                [str(link), "machine", "run", "--network", "none", "alpine:3.20", "true"],
                env=real_env, timeout=300,
            )
            check_real(f"{channel}-symlink", info, via_link, fail)
            remove_local_link(link, target)
            created_links.pop()

            # App bundle payload staged by bundle-payload for this channel.
            app = bundles[channel] / app_bundle_name(channel)
            bundle_cli = app / "Contents/Helpers" / info["cli"]
            if not app.is_dir():
                fail("bundle-present", f"{app_bundle_name(channel)} in {bundles[channel]}", "missing")
            else:
                actual_bundle = bundle_file_listing(app)
                expected_bundle = sorted(substitute_expected(bundle_template, channel).splitlines())
                if actual_bundle != expected_bundle:
                    missing = sorted(set(expected_bundle) - set(actual_bundle))[:5]
                    extra = sorted(set(actual_bundle) - set(expected_bundle))[:5]
                    fail("bundle-listing", f"expected list ({len(expected_bundle)} entries)",
                         f"{len(actual_bundle)} entries, missing {missing}, extra {extra}")
                guest = app / "Contents/Resources/guest-management-environment"
                if not guest.is_dir() or not any(p.is_file() for p in guest.rglob("*")):
                    fail("bundle-guest-env", "guest-management-environment with files", "missing or empty")
                plist = app / f"Contents/Resources/launchd/{info['helper_label']}.plist"
                if plist.is_file():
                    extracted = run(["plutil", "-extract", "Label", "raw", "-o", "-", str(plist)], timeout=60)
                    if extracted.returncode != 0 or extracted.stdout.strip() != info["helper_label"]:
                        fail("bundle-plist-label", f"plist Label {info['helper_label']}",
                             f"exit {extracted.returncode}: {extracted.stdout} {extracted.stderr}")
                for relative in [
                    f"Contents/Helpers/{info['cli']}",
                    f"Contents/Helpers/{info['mcp']}",
                    "Contents/Helpers/clankerd-vmspawn",
                    "Contents/Helpers/clankerd-network",
                    "Contents/Frameworks/libkrun.1.dylib",
                    "Contents/Frameworks/libkrunfw.5.dylib",
                ]:
                    check_macho(app / relative, info, "@executable_path/../Frameworks", fail)
                bundle_state = root / f"state-bundle-{channel}"
                bundle_runtime = root / f"run-bundle-{channel}"
                bundle_base = {
                    **os.environ,
                    "CLANKERD_STATE_DIR": str(bundle_state),
                    "CLANKERD_RUNTIME_DIR": str(bundle_runtime),
                    "CLANKERD_CACHE_DIR": str(root / "cache"),
                }
                for var in ("CLANKERD_INTERNAL_VMSPAWN", "CLANKERD_INTERNAL_VMSPAWN_LOCAL",
                            "CLANKERD_INTERNAL_LOCAL_GUESTD"):
                    bundle_base.pop(var, None)
                bundle_fake = {**bundle_base, "CLANKERD_INTERNAL_HYPERVISOR": "fake"}
                bundle_fake_run = run(
                    [str(bundle_cli), "machine", "run", "alpine:3.20", "sh", "-c", "echo ok"],
                    env=bundle_fake, timeout=600,
                )
                if bundle_fake_run.returncode != 0 or bundle_fake_run.stdout.strip() != "ok":
                    fail("bundle-fake-run", "bundle fake run prints ok and exits 0",
                         f"exit {bundle_fake_run.returncode}: {bundle_fake_run.stdout} {bundle_fake_run.stderr}")
                bundle_real = run(
                    [str(bundle_cli), "machine", "run", "--network", "none", "alpine:3.20", "true"],
                    env=bundle_base, timeout=300,
                )
                check_real(f"bundle-{channel}", info, bundle_real, fail)
                if make_local_link(link, bundle_cli, fail):
                    try:
                        via_bundle_link = run(
                            [str(link), "machine", "run", "--network", "none", "alpine:3.20", "true"],
                            env=bundle_base, timeout=300,
                        )
                        check_real(f"bundle-{channel}-symlink", info, via_bundle_link, fail)
                    finally:
                        remove_local_link(link, bundle_cli)
                if channel == "stable":
                    # A stable archive and a stable bundle share one state.
                    shared_state = root / "state-bundle-shared-stable"
                    shared_runtime = root / "run-bundle-shared-stable"
                    shared_base = {
                        **os.environ,
                        "CLANKERD_STATE_DIR": str(shared_state),
                        "CLANKERD_RUNTIME_DIR": str(shared_runtime),
                        "CLANKERD_CACHE_DIR": str(root / "cache"),
                    }
                    for var in ("CLANKERD_INTERNAL_VMSPAWN", "CLANKERD_INTERNAL_VMSPAWN_LOCAL",
                                "CLANKERD_INTERNAL_LOCAL_GUESTD"):
                        shared_base.pop(var, None)
                    shared_fake = {**shared_base, "CLANKERD_INTERNAL_HYPERVISOR": "fake"}
                    shared_name = "ck-bundle-shared"
                    run([str(prefix / "bin/vmctl"), "machine", "rm", "-f", shared_name], env=shared_fake, timeout=120)
                    try:
                        created_machine = run(
                            [str(prefix / "bin/vmctl"), "machine", "create", "--name", shared_name, "alpine:3.20", "true"],
                            env=shared_fake, timeout=600,
                        )
                        if created_machine.returncode != 0:
                            fail("bundle-shared-create", "archive vmctl creates a machine under the fake",
                                 f"exit {created_machine.returncode}: {created_machine.stdout} {created_machine.stderr}")
                        else:
                            listed = run([str(bundle_cli), "machine", "ls", "--all", "--output", "json"], env=shared_fake, timeout=300)
                            try:
                                records = json.loads(listed.stdout)
                                names = [r.get("name") for r in records if isinstance(r, dict)]
                            except ValueError:
                                names = []
                            if listed.returncode != 0 or shared_name not in names:
                                fail("bundle-shared-state", f"bundle vmctl ls lists {shared_name} created by the archive",
                                     f"exit {listed.returncode}: {listed.stdout} {listed.stderr}")
                    finally:
                        run([str(bundle_cli), "machine", "rm", "-f", shared_name], env=shared_fake, timeout=120)
        for link, target in reversed(created_links):
            remove_local_link(link, target)

    # A bad signing identity must fail the release with codesign's error.
    bad = run(["cmake", "--preset", args.channel,
               "-DCLANKERD_INTERNAL_SIGNING_IDENTITY=Developer ID Application: Nobody"],
              cwd=source, timeout=300)
    built_bad = run(["cmake", "--build", "--preset", args.channel, "--target", "release"],
                    cwd=source, timeout=1800)
    combined = bad.stdout + bad.stderr + built_bad.stdout + built_bad.stderr
    if built_bad.returncode == 0:
        fail("bad-identity", "release fails with an unknown identity", "exit 0")
    elif not any(phrase in combined.lower() for phrase in (
        "could not be found in the keychain", "identity not found", "no identity")):
        fail("bad-identity", "codesign's identity-not-found error", combined[-400:])
    restored = run(["cmake", "--preset", args.channel,
                    "-DCLANKERD_INTERNAL_SIGNING_IDENTITY=-"], cwd=source, timeout=300)
    rebuilt = run(["cmake", "--build", "--preset", args.channel, "--target", "release"],
                  cwd=source, timeout=1800)
    if restored.returncode != 0 or rebuilt.returncode != 0:
        fail("bad-identity-restore", "release succeeds again with ad hoc identity",
             f"configure {restored.returncode}, build {rebuilt.returncode}")

    # Notarize without credentials: non-zero, names the variables, and the
    # zip has exactly the archive's entry count.
    env = {k: v for k, v in os.environ.items() if k not in NOTARIZE_VARS}
    notarized = run(["cmake", "--build", "--preset", args.channel, "--target", "notarize"],
                    cwd=source, env=env, timeout=600)
    if notarized.returncode == 0:
        fail("notarize-no-credentials", "notarize exits non-zero without credentials", "exit 0")
    for var in NOTARIZE_VARS:
        if var not in notarized.stdout + notarized.stderr:
            fail("notarize-no-credentials", f"missing variable {var} named",
                 notarized.stdout[-400:] + notarized.stderr[-400:])
    zip_path = (source / f"build/cmake-{args.channel}/notarize/{bases[args.channel]}.zip")
    if not zip_path.is_file():
        fail("notarize-zip", f"zip at {zip_path}", "missing")
    elif args.channel in listings:
        counted = run(["zipinfo", "-1", str(zip_path)])
        if counted.returncode != 0:
            fail("notarize-zip", "zipinfo -1 readable", counted.stderr)
        elif len(counted.stdout.splitlines()) != len(tar_listing(
                args.release_dir / f"{bases[args.channel]}.tar.gz")):
            fail("notarize-zip-count", "zip entry count equals archive entry count",
                 f"zip {len(counted.stdout.splitlines())}, "
                 f"archive {len(tar_listing(args.release_dir / f'{bases[args.channel]}.tar.gz'))}")

    for failure in failures:
        print(failure)
    return 1 if failures else 0


def check_real(check, info, result, fail):
    output = result.stdout + result.stderr
    if result.returncode == 0:
        fail(f"real-hypervisor-{check}", "machine run fails without nested virtualization",
             "exit 0")
    if "Hypervisor.framework" not in output:
        fail(f"real-hypervisor-{check}", "output contains Hypervisor.framework",
             output[-400:])
    for forbidden in ("No such file", "Library not loaded", "clankerd-vmspawn not found"):
        if forbidden in output:
            fail(f"real-hypervisor-{check}", f"output without {forbidden!r}",
                 output[-400:])


if __name__ == "__main__":
    raise SystemExit(main())
