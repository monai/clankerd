#!/usr/bin/env python3
"""Check both channels' headless release archives and bundle payloads.

Usage: verify-package.py --source-dir DIR --channel stable|dev
    --release-dir DIR --bundle-dir DIR
    --other-channel stable|dev --other-release-dir DIR --other-bundle-dir DIR

On failure prints `FAIL <check>: expected ..., got ...` and exits 1.
Quiet on success.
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
        "helper_program": "clankerd-network",
        "roger_roger_bundle_id": "io.clankerd.rogerroger",
        "pool_first": 65,
        "pool_last": 127,
        "bundle": "Roger Roger.app",
    },
    "dev": {
        "directory": "clankerd-dev",
        "cli": "vmctl-dev",
        "mcp": "clankerd-mcp-dev",
        "signing_prefix": "io.clankerd.dev.",
        "helper_label": "io.clankerd.network.dev",
        "helper_program": "clankerd-network-dev",
        "roger_roger_bundle_id": "io.clankerd.rogerroger.dev",
        "pool_first": 160,
        "pool_last": 223,
        "bundle": "Roger Roger Dev.app",
    },
}


def helper_program(channel: str) -> str:
    return CHANNELS[channel]["helper_program"]


def helper_log(channel: str) -> str:
    # The helper log is the helper program name plus `.log`.
    return f"{helper_program(channel)}.log"


def count_weak_check_lines(log_text: str) -> int:
    return sum(1 for line in log_text.splitlines() if "weak caller check" in line)


def default_state_dir(home: Path, directory: str) -> Path:
    return home / "Library" / "Application Support" / directory


def roger_roger_bundle_id(channel: str) -> str:
    return CHANNELS[channel]["roger_roger_bundle_id"]


def pool_range(channel: str) -> tuple[int, int]:
    return (CHANNELS[channel]["pool_first"], CHANNELS[channel]["pool_last"])


def first_pool_subnet(channel: str) -> str:
    return f"192.168.{pool_range(channel)[0]}.0/24"


def subnet_in_pool(subnet: str, channel: str) -> bool:
    try:
        address, prefix = subnet.split("/", 1)
        octets = address.split(".")
        if len(octets) != 4 or prefix != "24":
            return False
        third = int(octets[2])
    except (ValueError, IndexError):
        return False
    first, last = pool_range(channel)
    return first <= third <= last and octets[0] == "192" and octets[1] == "168" and octets[3] == "0"


def version_output_ok(output: str, channel: str, version: str) -> bool:
    parts = output.split()
    return (
        len(parts) >= 2
        and parts[0] == CHANNELS[channel]["cli"]
        and parts[1] == version
        and f"({channel})" in output
    )


def names_from_json_list(text: str) -> list[str]:
    try:
        records = json.loads(text)
    except ValueError:
        return []
    if not isinstance(records, list):
        return []
    return [r["name"] for r in records if isinstance(r, dict) and isinstance(r.get("name"), str)]


def app_bundle_name(channel: str) -> str:
    return CHANNELS[channel]["bundle"]


def bundle_file_listing(app: Path) -> list[str]:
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
        .replace("__HELPER__", info["helper_program"])
    )


def file_only(entries: list[str]) -> list[str]:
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


def json_list(result, check, fail):
    try:
        records = json.loads(result.stdout)
    except ValueError:
        fail(check, "a JSON array", f"exit {result.returncode}: {result.stdout[:300]} {result.stderr[:300]}")
        return []
    if not isinstance(records, list):
        fail(check, "a JSON array", f"got {type(records).__name__}: {result.stdout[:300]}")
        return []
    return records


def expect_ok(result, check, expected, fail):
    if result.returncode != 0:
        fail(check, expected, f"exit {result.returncode}: {result.stdout[-300:]} {result.stderr[-300:]}")
    return result.returncode == 0


def machine_status(cli, name, env, check, fail):
    result = run([cli, "machine", "inspect", name, "--output", "json"], env=env, timeout=120)
    if result.returncode != 0:
        fail(check, f"{name} inspect exits 0", f"exit {result.returncode}: {result.stdout[-200:]} {result.stderr[-200:]}")
        return None
    records = json_list(result, check, fail)
    if not records or not isinstance(records[0], dict):
        fail(check, f"{name} inspect returns one record", repr(records)[:300])
        return None
    state = records[0].get("state")
    return state.get("status") if isinstance(state, dict) else None


def check_version(cli, channel, version, fail, label="version"):
    result = run([cli, "--version"], timeout=60)
    if result.returncode != 0 or not version_output_ok(result.stdout + result.stderr, channel, version):
        fail(label, f"{CHANNELS[channel]['cli']} {version} ({channel})", f"exit {result.returncode}: {result.stdout} {result.stderr}")


def check_default_state(cli, channel, fail):
    other = "dev" if channel == "stable" else "stable"
    with tempfile.TemporaryDirectory(prefix="ck-default-") as temp:
        home = Path(temp)
        runtime = home / "runtime"
        env = {**os.environ, "HOME": str(home), "CLANKERD_RUNTIME_DIR": str(runtime)}
        for var in ("CLANKERD_STATE_DIR", "CLANKERD_CACHE_DIR",
                    "CLANKERD_INTERNAL_HYPERVISOR", "CLANKERD_INTERNAL_FAKE_GUEST",
                    "CLANKERD_INTERNAL_VMSPAWN", "CLANKERD_INTERNAL_VMSPAWN_LOCAL",
                    "CLANKERD_INTERNAL_LOCAL_GUESTD"):
            env.pop(var, None)
        result = run([cli, "machine", "ls", "--all", "--output", "json"], env=env, timeout=120)
        if result.returncode != 0:
            fail(f"{channel}-default-state", "machine ls with default state dir exits 0",
                 f"exit {result.returncode}: {result.stdout} {result.stderr}")
            return
        if not default_state_dir(home, CHANNELS[channel]["directory"]).is_dir():
            fail(f"{channel}-default-state", f"default state dir {CHANNELS[channel]['directory']} created",
                 f"missing under {home}")
        if default_state_dir(home, CHANNELS[other]["directory"]).exists():
            fail(f"{channel}-default-state", f"only {CHANNELS[channel]['directory']} created", "other channel dir present")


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


def check_fake_journey(cli, fake_env, channel, label, fail):
    """Fake-hypervisor journey for one packaged CLI: image, network, volume,
    lifecycle, logs, exec (plain, stdin, terminal), stop/kill/restart/remove.
    Cleans up only what it created."""
    name = "ck-life"
    net = "ck-net"
    vol = "ck-vol"
    def c(check, *args, **kw):
        return f"{label}-{check}"
    try:
        pulled = run([cli, "image", "pull", "alpine:3.20"], env=fake_env, timeout=600)
        expect_ok(pulled, c("image-pull"), "image pull exits 0", fail)
        listed = run([cli, "image", "ls", "--output", "json"], env=fake_env, timeout=120)
        records = json_list(listed, c("image-ls"), fail) if listed.returncode == 0 else []
        if not any(isinstance(r, dict) and "alpine:3.20" in str(r.get("references", [])) for r in records):
            fail(c("image-ls"), "image ls lists alpine:3.20", repr(records)[:400])
        subnet = first_pool_subnet(channel)
        created_net = run([cli, "network", "create", "--mode", "host-only", "--subnet", subnet, net], env=fake_env, timeout=120)
        expect_ok(created_net, c("network-create"), f"network create with {subnet} exits 0", fail)
        inspected = run([cli, "network", "inspect", net, "--output", "json"], env=fake_env, timeout=120)
        nets = json_list(inspected, c("network-inspect"), fail) if inspected.returncode == 0 else []
        ok = bool(nets) and isinstance(nets[0], dict) and nets[0].get("name") == net and nets[0].get("mode") == "host-only" and any(s.get("address") == subnet.split("/")[0] and s.get("prefix_len") == 24 for s in nets[0].get("ipv4", {}).get("subnets", []))
        if not ok:
            fail(c("network-inspect"), f"{net} host-only with {subnet} in pool {pool_range(channel)}", repr(nets)[:400])
        auto = run([cli, "network", "create", "ck-auto"], env=fake_env, timeout=120)
        expect_ok(auto, c("network-create-automatic"), "automatic network create exits 0", fail)
        created_vol = run([cli, "volume", "create", "--size", "4M", vol], env=fake_env, timeout=120)
        expect_ok(created_vol, c("volume-create"), "volume create exits 0", fail)
        vols = run([cli, "volume", "ls", "--output", "json"], env=fake_env, timeout=120)
        vol_records = json_list(vols, c("volume-ls"), fail) if vols.returncode == 0 else []
        if vol not in names_from_json_list(vols.stdout):
            fail(c("volume-ls"), f"volume ls lists {vol}", repr(vol_records)[:300])
        created = run([cli, "machine", "create", "--name", name, "--network", net, "-v", f"{vol}:/data", "alpine:3.20", "sh", "-c", "echo ck-life-log; sleep 600"], env=fake_env, timeout=600)
        expect_ok(created, c("machine-create"), "machine create exits 0", fail)
        if machine_status(cli, name, fake_env, c("machine-created"), fail) != "created":
            fail(c("machine-created"), "inspect status created", "other status")
        started = run([cli, "machine", "start", name], env=fake_env, timeout=300)
        expect_ok(started, c("machine-start"), "machine start exits 0", fail)
        if machine_status(cli, name, fake_env, c("machine-running"), fail) != "running":
            fail(c("machine-running"), "inspect status running", "other status")
        logs = run([cli, "machine", "logs", name], env=fake_env, timeout=120)
        if logs.returncode != 0 or "ck-life-log" not in logs.stdout:
            fail(c("machine-logs"), "logs contain ck-life-log", f"exit {logs.returncode}: {logs.stdout[-200:]} {logs.stderr[-200:]}")
        executed = run([cli, "machine", "exec", name, "sh", "-c", "echo out; echo err >&2; exit 4"], env=fake_env, timeout=120)
        if executed.returncode != 4 or executed.stdout != "out\n" or executed.stderr != "err\n":
            fail(c("exec"), "exec exits 4, stdout 'out', stderr 'err'", f"exit {executed.returncode}: stdout={executed.stdout!r} stderr={executed.stderr!r}")
        piped = subprocess.run([cli, "machine", "exec", "-i", name, "cat"], env=fake_env, input="hello\n", capture_output=True, text=True, timeout=120)
        if piped.returncode != 0 or piped.stdout != "hello\n":
            fail(c("exec-stdin"), "exec -i cat echoes hello", f"exit {piped.returncode}: {piped.stdout!r} {piped.stderr!r}")
        tty = run(["script", "-q", "/dev/null", cli, "machine", "exec", "-it", name, "sh", "-c", "tty; stty size"], env=fake_env, timeout=120)
        tty_out = tty.stdout + tty.stderr
        if tty.returncode != 0 or "/dev/ttys" not in tty_out or not re.search(r"\d+ \d+", tty_out):
            fail(c("exec-tty"), "exec -it reports /dev/ttys and a size", f"exit {tty.returncode}: {tty_out[-300:]}")
        stopped = run([cli, "machine", "stop", name], env=fake_env, timeout=120)
        expect_ok(stopped, c("machine-stop"), "machine stop exits 0", fail)
        if machine_status(cli, name, fake_env, c("machine-stopped"), fail) == "running":
            fail(c("machine-stopped"), "inspect status not running after stop", "running")
        restarted = run([cli, "machine", "start", name], env=fake_env, timeout=300)
        expect_ok(restarted, c("machine-restart"), "machine start again exits 0", fail)
        killed = run([cli, "machine", "kill", name], env=fake_env, timeout=120)
        expect_ok(killed, c("machine-kill"), "machine kill exits 0", fail)
        if machine_status(cli, name, fake_env, c("machine-killed"), fail) == "running":
            fail(c("machine-killed"), "inspect status not running after kill", "running")
        removed = run([cli, "machine", "rm", name], env=fake_env, timeout=120)
        expect_ok(removed, c("machine-rm"), "machine rm exits 0", fail)
        ls = run([cli, "machine", "ls", "--all", "--output", "json"], env=fake_env, timeout=120)
        if name in names_from_json_list(ls.stdout):
            fail(c("machine-removed"), f"machine ls --all without {name}", ls.stdout[:300])
    finally:
        run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
        run([cli, "network", "rm", "ck-auto"], env=fake_env, timeout=120)
        run([cli, "network", "rm", net], env=fake_env, timeout=120)
        run([cli, "volume", "rm", vol], env=fake_env, timeout=120)


def check_mcp_sees_cli(cli, mcp, fake_env, label, fail):
    name = "ck-mcp"
    run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
    proc = subprocess.Popen([mcp], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=fake_env)
    try:
        def request(req_id, method, params=None):
            message = {"jsonrpc": "2.0", "id": req_id, "method": method}
            if params is not None:
                message["params"] = params
            proc.stdin.write(json.dumps(message) + "\n"); proc.stdin.flush()
            while line := proc.stdout.readline():
                try:
                    response = json.loads(line)
                except ValueError:
                    continue
                if response.get("id") == req_id:
                    return response
            fail(f"{label}-mcp", f"MCP response id {req_id}", "stdout closed")
            return {}
        try:
            init = request(1, "initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "verify-package", "version": "1"}})
            expected_mcp = Path(mcp).name
            if init.get("result", {}).get("serverInfo", {}).get("name") != expected_mcp:
                fail(f"{label}-mcp-initialize", f"serverInfo name {expected_mcp}", repr(init)[:300])
            proc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"); proc.stdin.flush()
            first = request(2, "tools/call", {"name": "machine_ls", "arguments": {"all": True}})
            if first.get("result", {}).get("structuredContent", {}).get("result") not in ([], None):
                # Empty state for this layout: first call must not list ck-mcp.
                if name in names_from_json_list(json.dumps(first.get("result", {}).get("structuredContent", {}).get("result", []))):
                    fail(f"{label}-mcp-empty", f"machine_ls before CLI run without {name}", repr(first)[:300])
            started = run([cli, "machine", "run", "--detach", "--name", name, "alpine:3.20", "sleep", "600"], env=fake_env, timeout=600)
            expect_ok(started, f"{label}-mcp-cli-run", "CLI detached run exits 0", fail)
            second = request(3, "tools/call", {"name": "machine_ls", "arguments": {"all": True}})
            records = second.get("result", {}).get("structuredContent", {}).get("result", [])
            if not isinstance(records, list) or not any(isinstance(r, dict) and r.get("name") == name for r in records):
                fail(f"{label}-mcp-sees-cli", f"same MCP server lists {name} started by CLI", repr(records)[:400])
            killed = run([cli, "machine", "kill", name], env=fake_env, timeout=120)
            expect_ok(killed, f"{label}-mcp-cli-kill", "CLI kill exits 0", fail)
            inspected = request(4, "tools/call", {"name": "machine_inspect", "arguments": {"machines": [name]}})
            irecords = inspected.get("result", {}).get("structuredContent", {}).get("result", [])
            status = None
            if isinstance(irecords, list) and irecords and isinstance(irecords[0], dict):
                status = irecords[0].get("state", {}).get("status")
            if status == "running" or status is None:
                fail(f"{label}-mcp-sees-kill", f"machine_inspect after CLI kill not running (got {status})", repr(irecords)[:400])
        except Exception as error:
            fail(f"{label}-mcp", "MCP journey completes", f"{type(error).__name__}: {error}")
    finally:
        try:
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=10)
        except Exception:
            proc.kill(); proc.wait(timeout=10)
        run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)


def helper_registered(channel):
    return run(["launchctl", "print", f"system/{CHANNELS[channel]['helper_label']}"], timeout=60).returncode == 0


def restore_helper(cli, channel, was_registered, base_env, fail):
    if was_registered:
        installed = sudo_env([cli, "helper", "install"], base_env)
        if installed.returncode != 0 or not helper_registered(channel):
            fail(f"{channel}-helper-restore", "helper as found: registered", f"exit {installed.returncode}: {installed.stdout} {installed.stderr}")
    else:
        removed = sudo_env([cli, "helper", "uninstall"], base_env)
        if removed.returncode != 0 or helper_registered(channel):
            fail(f"{channel}-helper-restore", "helper as found: not registered", f"exit {removed.returncode}: {removed.stdout} {removed.stderr}")


def check_helper(prefix, channel, info, base_env, fake_env, fail):
    """Helper install/status/reinstall/in-use/uninstall + foreign callers, as root via sudo."""
    other_channel = "dev" if channel == "stable" else "stable"
    other_info = CHANNELS[other_channel]
    cli = str(prefix / f"bin/{info['cli']}")
    helper_file = Path("/Library/PrivilegedHelperTools") / helper_program(channel)
    plist = Path("/Library/LaunchDaemons") / f"{info['helper_label']}.plist"
    label = f"system/{info['helper_label']}"
    was_registered = helper_registered(channel)

    def status_json(check="helper-status"):
        result = run([cli, "helper", "status", "--output", "json"], env=base_env, timeout=60)
        if result.returncode != 0:
            fail(f"{channel}-{check}", "status exits 0", f"exit {result.returncode}: {result.stdout} {result.stderr}")
            return None
        try:
            return json.loads(result.stdout)
        except ValueError:
            fail(f"{channel}-{check}-json", "status prints one JSON object", result.stdout[:400])
            return None

    try:
        as_user = run([cli, "helper", "install"], env=base_env, timeout=60)
        if as_user.returncode == 0 or "sudo" not in as_user.stdout + as_user.stderr:
            fail(f"{channel}-helper-install-non-root", "non-root install fails mentioning sudo", f"exit {as_user.returncode}: {as_user.stdout} {as_user.stderr}")
        installed = sudo_env([cli, "helper", "install"], base_env)
        if installed.returncode != 0:
            fail(f"{channel}-helper-install", "root install exits 0", f"exit {installed.returncode}: {installed.stdout} {installed.stderr}")
        if not helper_file.is_file():
            fail(f"{channel}-helper-installed-file", f"{helper_program(channel)} in /Library/PrivilegedHelperTools", "missing")
        elif (helper_file.stat().st_uid, helper_file.stat().st_gid) != (0, 0):
            fail(f"{channel}-helper-installed-owner", "helper owned by root:wheel", f"uid={helper_file.stat().st_uid} gid={helper_file.stat().st_gid}")
        if not plist.is_file():
            fail(f"{channel}-helper-installed-plist", f"{info['helper_label']}.plist in /Library/LaunchDaemons", "missing")
        else:
            extracted = run(["plutil", "-extract", "AssociatedBundleIdentifiers", "json", "-o", "-", str(plist)], timeout=60)
            expected_bundle = json.dumps([roger_roger_bundle_id(channel)])
            if extracted.returncode != 0 or extracted.stdout.strip() != expected_bundle:
                fail(f"{channel}-helper-plist-bundle", f"AssociatedBundleIdentifiers {expected_bundle}", f"exit {extracted.returncode}: {extracted.stdout} {extracted.stderr}")
        if not helper_registered(channel):
            fail(f"{channel}-helper-registered", f"launchctl print {label} exits 0", "non-zero")
        status = status_json()
        if status is not None and (set(status) != {"installed", "running", "installed_version", "version", "matches"} or status.get("installed") is not True or status.get("matches") is not True or status.get("installed_version") != status.get("version")):
            fail(f"{channel}-helper-status", "installed and matches true, versions equal, exactly five fields", repr(status))
        again = sudo_env([cli, "helper", "install"], base_env)
        if again.returncode != 0:
            fail(f"{channel}-helper-reinstall", "second install exits 0", f"exit {again.returncode}: {again.stdout} {again.stderr}")
        status = status_json()
        if status is not None and (status.get("installed") is not True or status.get("matches") is not True):
            fail(f"{channel}-helper-reinstall-status", "status still installed and matches after reinstall", repr(status))
        name = "ck-helper-in-use"
        run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
        try:
            started = run([cli, "machine", "run", "--detach", "--name", name, "alpine:3.20", "sleep", "600"], env=fake_env, timeout=600)
            if started.returncode != 0:
                fail(f"{channel}-helper-in-use-start", "fake detached run exits 0", f"exit {started.returncode}: {started.stdout} {started.stderr}")
            else:
                refused = sudo_env([cli, "helper", "install"], fake_env)
                if refused.returncode == 0 or name not in refused.stdout + refused.stderr:
                    fail(f"{channel}-helper-in-use", f"install refused naming {name}", f"exit {refused.returncode}: {refused.stdout} {refused.stderr}")
        finally:
            run([cli, "machine", "rm", "-f", name], env=fake_env, timeout=120)
        real_env = {k: v for k, v in base_env.items() if k != "CLANKERD_INTERNAL_HYPERVISOR"}
        weak_name = "ck-helper-weak"
        run([cli, "machine", "rm", "-f", weak_name], env=fake_env, timeout=120)
        try:
            created = run([cli, "machine", "create", "--name", weak_name, "alpine:3.20", "true"], env=fake_env, timeout=600)
            if created.returncode != 0:
                fail(f"{channel}-helper-weak-create", "fake create exits 0", f"exit {created.returncode}: {created.stdout} {created.stderr}")
            else:
                sudo_run("truncate", "-s", "0", f"/var/log/{helper_log(channel)}")
                for _ in range(3):
                    run([cli, "machine", "start", weak_name], env=real_env, timeout=300)
                log_path = Path(f"/var/log/{helper_log(channel)}")
                log_text = log_path.read_text(errors="replace") if log_path.is_file() else ""
                if count_weak_check_lines(log_text) != 1:
                    fail(f"{channel}-helper-weak-check-once", "weak caller check logged exactly once for 3 accepted connections", f"count={count_weak_check_lines(log_text)} in {log_text[-400:]}")
        finally:
            run([cli, "machine", "rm", "-f", weak_name], env=fake_env, timeout=120)
        foreign_name = "ck-helper-foreign"
        run([cli, "machine", "rm", "-f", foreign_name], env=fake_env, timeout=120)
        created = run([cli, "machine", "create", "--name", foreign_name, "alpine:3.20", "true"], env=fake_env, timeout=600)
        if created.returncode != 0:
            fail(f"{channel}-helper-foreign-create", "fake create exits 0", f"exit {created.returncode}: {created.stdout} {created.stderr}")
        else:
            warm = run([cli, "machine", "start", foreign_name], env=real_env, timeout=300)
            if warm.returncode == 0 or "Hypervisor.framework" not in warm.stdout + warm.stderr:
                fail(f"{channel}-helper-foreign-warmup", "good prefix reaches Hypervisor.framework", f"exit {warm.returncode}: {(warm.stdout + warm.stderr)[-400:]}")
            for identifier in ("com.example.evil", f"{other_info['signing_prefix']}{other_info['cli']}"):
                foreign_prefix = prefix.parent / f"pfx-foreign-{channel}"
                shutil.rmtree(foreign_prefix, ignore_errors=True)
                try:
                    shutil.copytree(prefix, foreign_prefix, symlinks=True)
                    foreign_cli = str(foreign_prefix / f"bin/{info['cli']}")
                    signed = run(["codesign", "-f", "-s", "-", "-i", identifier, "--options", "runtime", foreign_cli], timeout=120)
                    if signed.returncode != 0:
                        fail(f"{channel}-helper-foreign-sign", f"codesign {identifier} exits 0", f"exit {signed.returncode}: {signed.stdout} {signed.stderr}")
                        continue
                    sudo_run("truncate", "-s", "0", f"/var/log/{helper_log(channel)}")
                    try:
                        foreign = run([foreign_cli, "machine", "start", foreign_name], env=real_env, timeout=30)
                    except subprocess.TimeoutExpired:
                        fail(f"{channel}-helper-foreign-rejected", f"{identifier} fails within 30 s", "timed out")
                        continue
                    output = foreign.stdout + foreign.stderr
                    if foreign.returncode == 0 or "Hypervisor.framework" in output:
                        fail(f"{channel}-helper-foreign-rejected", f"{identifier} fails without Hypervisor.framework", f"exit {foreign.returncode}: {output[-400:]}")
                    elif not any(word in output for word in ("refused", "did not answer", "unavailable")):
                        fail(f"{channel}-helper-foreign-rejected", f"{identifier} fails saying the helper refused or did not answer", f"exit {foreign.returncode}: {output[-400:]}")
                    log_path = Path(f"/var/log/{helper_log(channel)}")
                    log_text = log_path.read_text(errors="replace") if log_path.is_file() else ""
                    pattern = r"pid \d+.*" + re.escape(identifier) + r"|" + re.escape(identifier) + r".*pid \d+"
                    if not re.search(pattern, log_text):
                        fail(f"{channel}-helper-foreign-log", f"helper log has pid and {identifier}", log_text[-400:])
                finally:
                    shutil.rmtree(foreign_prefix, ignore_errors=True)
        run([cli, "machine", "rm", "-f", foreign_name], env=fake_env, timeout=120)
        removed = sudo_env([cli, "helper", "uninstall"], base_env)
        if removed.returncode != 0:
            fail(f"{channel}-helper-uninstall", "root uninstall exits 0", f"exit {removed.returncode}: {removed.stdout} {removed.stderr}")
        if helper_registered(channel):
            fail(f"{channel}-helper-uninstalled", f"launchctl print {label} fails after uninstall", "exit 0")
        if helper_file.exists() or plist.exists():
            fail(f"{channel}-helper-uninstalled-files", "helper file and plist removed", f"file={helper_file.exists()} plist={plist.exists()}")
        status = status_json()
        if status is not None and status.get("installed") is not False:
            fail(f"{channel}-helper-uninstalled-status", "status installed false after uninstall", repr(status))
    finally:
        restore_helper(cli, channel, was_registered, base_env, fail)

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
                (f"libexec/{info['directory']}/{info['helper_program']}", f"@executable_path/../../lib/{info['directory']}"),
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

            version = workspace_version(source)
            archive_cli = str(prefix / f"bin/{info['cli']}")
            archive_mcp = str(prefix / f"bin/{info['mcp']}")
            check_version(archive_cli, channel, version, fail, f"{channel}-archive-version")
            check_default_state(archive_cli, channel, fail)
            mcp_version = run([archive_mcp, "--version"], timeout=60)
            if mcp_version.returncode != 0 or version not in mcp_version.stdout or channel not in mcp_version.stdout:
                fail(f"{channel}-archive-mcp-version", f"mcp --version contains {version} and {channel}", f"exit {mcp_version.returncode}: {mcp_version.stdout} {mcp_version.stderr}")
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
            check_fake_journey(archive_cli, fake_env, channel, f"{channel}-archive", fail)
            check_mcp_sees_cli(archive_cli, archive_mcp, fake_env, f"{channel}-archive", fail)
            real_env = {k: v for k, v in base_env.items() if k != "CLANKERD_INTERNAL_HYPERVISOR"}
            real = run([archive_cli, "machine", "run", "--network", "none", "alpine:3.20", "true"], env=real_env, timeout=300)
            check_real(channel, info, real, fail)
            check_helper(prefix, channel, info, base_env, fake_env, fail)
            link = Path("/usr/local/bin") / info["cli"]
            target = prefix / f"bin/{info['cli']}"
            if not make_local_link(link, target, fail):
                continue
            created_links.append((link, target))
            via_link = run([str(link), "machine", "run", "--network", "none", "alpine:3.20", "true"], env=real_env, timeout=300)
            check_real(f"{channel}-symlink", info, via_link, fail)
            link_version = run([str(link), "--version"], timeout=60)
            if link_version.returncode != 0 or not version_output_ok(link_version.stdout, channel, version):
                fail(f"{channel}-symlink-version", f"symlinked --version {version} ({channel})", f"exit {link_version.returncode}: {link_version.stdout} {link_version.stderr}")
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
                    f"Contents/Helpers/{info['helper_program']}",
                    "Contents/Frameworks/libkrun.1.dylib",
                    "Contents/Frameworks/libkrunfw.5.dylib",
                ]:
                    check_macho(app / relative, info, "@executable_path/../Frameworks", fail)
                check_version(str(bundle_cli), channel, version, fail, f"{channel}-bundle-version")
                bundle_mcp = app / "Contents/Helpers" / info["mcp"]
                mcp_version = run([str(bundle_mcp), "--version"], timeout=60)
                if mcp_version.returncode != 0 or version not in mcp_version.stdout or channel not in mcp_version.stdout:
                    fail(f"{channel}-bundle-mcp-version", f"mcp --version contains {version} and {channel}", f"exit {mcp_version.returncode}: {mcp_version.stdout} {mcp_version.stderr}")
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
                check_fake_journey(str(bundle_cli), bundle_fake, channel, f"{channel}-bundle", fail)
                check_mcp_sees_cli(str(bundle_cli), str(bundle_mcp), bundle_fake, f"{channel}-bundle", fail)
                bundle_real = run([str(bundle_cli), "machine", "run", "--network", "none", "alpine:3.20", "true"], env=bundle_base, timeout=300)
                check_real(f"bundle-{channel}", info, bundle_real, fail)
                if make_local_link(link, bundle_cli, fail):
                    try:
                        via_bundle_link = run([str(link), "machine", "run", "--network", "none", "alpine:3.20", "true"], env=bundle_base, timeout=300)
                        check_real(f"bundle-{channel}-symlink", info, via_bundle_link, fail)
                        link_version = run([str(link), "--version"], timeout=60)
                        if link_version.returncode != 0 or not version_output_ok(link_version.stdout, channel, version):
                            fail(f"{channel}-bundle-symlink-version", f"symlinked --version {version} ({channel})", f"exit {link_version.returncode}: {link_version.stdout} {link_version.stderr}")
                    finally:
                        remove_local_link(link, bundle_cli)
                if True:
                    # An archive and its channel's bundle share one state.
                    shared_state = root / f"state-bundle-shared-{channel}"
                    shared_runtime = root / f"run-bundle-shared-{channel}"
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
                    run([str(prefix / f"bin/{info['cli']}"), "machine", "rm", "-f", shared_name], env=shared_fake, timeout=120)
                    try:
                        created_machine = run(
                            [str(prefix / f"bin/{info['cli']}"), "machine", "create", "--name", shared_name, "alpine:3.20", "true"],
                            env=shared_fake, timeout=600,
                        )
                        if created_machine.returncode != 0:
                            fail(f"{channel}-bundle-shared-create", "archive vmctl creates a machine under the fake",
                                 f"exit {created_machine.returncode}: {created_machine.stdout} {created_machine.stderr}")
                        else:
                            listed = run([str(bundle_cli), "machine", "ls", "--all", "--output", "json"], env=shared_fake, timeout=300)
                            try:
                                records = json.loads(listed.stdout)
                                names = [r.get("name") for r in records if isinstance(r, dict)]
                            except ValueError:
                                names = []
                            if listed.returncode != 0 or shared_name not in names:
                                fail(f"{channel}-bundle-shared-state", f"bundle vmctl ls lists {shared_name} created by the archive",
                                     f"exit {listed.returncode}: {listed.stdout} {listed.stderr}")
                    finally:
                        run([str(bundle_cli), "machine", "rm", "-f", shared_name], env=shared_fake, timeout=120)
        for link, target in reversed(created_links):
            remove_local_link(link, target)

    def artifact_cli(channel):
        return str(source / f"build/artifact-{channel}/darwin-arm64/{CHANNELS[channel]['cli']}")
    with tempfile.TemporaryDirectory(prefix="ck-side-") as side_temp:
        side_root = Path(side_temp)
        side_envs = {}
        for channel in ("stable", "dev"):
            side_envs[channel] = {**os.environ, "CLANKERD_STATE_DIR": str(side_root / f"state-{channel}"), "CLANKERD_RUNTIME_DIR": str(side_root / f"run-{channel}"), "CLANKERD_CACHE_DIR": str(side_root / "cache"), "CLANKERD_INTERNAL_HYPERVISOR": "fake"}
        was = {channel: helper_registered(channel) for channel in ("stable", "dev")}
        try:
            for channel in ("stable", "dev"):
                installed = sudo_env([artifact_cli(channel), "helper", "install"], side_envs[channel])
                if installed.returncode != 0 or not helper_registered(channel):
                    fail(f"side-by-side-helper-{channel}", f"{channel} helper registered", f"exit {installed.returncode}: {installed.stdout} {installed.stderr}")
            if not (helper_registered("stable") and helper_registered("dev")):
                fail("side-by-side-helpers", "both helpers registered at once", f"stable={helper_registered('stable')} dev={helper_registered('dev')}")
            removed = sudo_env([artifact_cli("stable"), "helper", "uninstall"], side_envs["stable"])
            if removed.returncode != 0 or helper_registered("stable") or not helper_registered("dev"):
                fail("side-by-side-helper-uninstall", "stable uninstall leaves dev registered", f"exit {removed.returncode}: stable={helper_registered('stable')} dev={helper_registered('dev')}")
            created = run([artifact_cli("stable"), "machine", "create", "--name", "ck-side-stable", "alpine:3.20", "true"], env=side_envs["stable"], timeout=600)
            if created.returncode != 0:
                fail("side-by-side-state-create", "stable create exits 0", f"exit {created.returncode}: {created.stdout} {created.stderr}")
            else:
                dev_ls = run([artifact_cli("dev"), "machine", "ls", "--all", "--output", "json"], env=side_envs["dev"], timeout=120)
                if "ck-side-stable" in names_from_json_list(dev_ls.stdout):
                    fail("side-by-side-state", "dev ls does not list stable machine", dev_ls.stdout[:300])
                stable_ls = run([artifact_cli("stable"), "machine", "ls", "--all", "--output", "json"], env=side_envs["stable"], timeout=120)
                if "ck-side-stable" not in names_from_json_list(stable_ls.stdout):
                    fail("side-by-side-state", "stable ls lists ck-side-stable", stable_ls.stdout[:300])
        finally:
            run([artifact_cli("stable"), "machine", "rm", "-f", "ck-side-stable"], env=side_envs["stable"], timeout=120)
            for channel in ("stable", "dev"):
                restore_helper(artifact_cli(channel), channel, was[channel], side_envs[channel], fail)
        # Store version mismatch: rewrite <state>/store-version, expect both numbers.
        store_state = side_root / "store-state"; store_runtime = side_root / "store-run"
        store_env = {**os.environ, "CLANKERD_STATE_DIR": str(store_state), "CLANKERD_RUNTIME_DIR": str(store_runtime), "CLANKERD_CACHE_DIR": str(side_root / "cache")}
        cli = artifact_cli(args.channel)
        first = run([cli, "machine", "ls", "--all", "--output", "json"], env=store_env, timeout=120)
        expect_ok(first, "store-version-init", "first ls creates a store", fail)
        version_file = store_state / "store-version"
        current = version_file.read_text().strip() if version_file.is_file() else ""
        if current != "1":
            fail("store-version-init", "recorded store version 1", repr(current))
        for recorded in ("2", "0"):
            version_file.write_text(recorded + "\n")
            mismatch = run([cli, "machine", "ls", "--all", "--output", "json"], env=store_env, timeout=120)
            output = mismatch.stdout + mismatch.stderr
            if mismatch.returncode == 0 or f"store is version {recorded}" not in output or "requires version 1" not in output:
                fail(f"store-version-{recorded}", f"mismatch naming store {recorded} and binary 1", f"exit {mismatch.returncode}: {output[-300:]}")
        version_file.write_text("1\n")

    protocol_file = source / "crates" / "clankerd-network-ipc" / "src" / "lib.rs"
    original_protocol = protocol_file.read_text()
    protocol_state = None
    try:
        protocol_state = tempfile.TemporaryDirectory(prefix="ck-protocol-")
        protocol_root = Path(protocol_state.name)
        protocol_env = {**os.environ, "CLANKERD_STATE_DIR": str(protocol_root / "state"), "CLANKERD_RUNTIME_DIR": str(protocol_root / "run"), "CLANKERD_CACHE_DIR": str(protocol_root / "cache")}
        cli = artifact_cli(args.channel)
        was_protocol = helper_registered(args.channel)
        installed = sudo_env([cli, "helper", "install"], protocol_env)
        if installed.returncode != 0:
            fail("protocol-install", "helper install for protocol check exits 0", f"exit {installed.returncode}: {installed.stdout} {installed.stderr}")
        match = re.search(r"pub const PROTOCOL_VERSION: u64 = (\d+);", original_protocol)
        if not match:
            fail("protocol-source", "PROTOCOL_VERSION constant in source", "constant not found")
        else:
            current_version = int(match.group(1)); bumped_version = current_version + 1
            protocol_file.write_text(original_protocol.replace(f"pub const PROTOCOL_VERSION: u64 = {current_version};", f"pub const PROTOCOL_VERSION: u64 = {bumped_version};", 1))
            configured = run(["cmake", "--preset", args.channel], cwd=source, timeout=300)
            rebuilt = run(["cmake", "--build", "--preset", args.channel, "--target", "release"], cwd=source, timeout=1800)
            if configured.returncode != 0 or rebuilt.returncode != 0:
                fail("protocol-rebuild", f"release rebuild with protocol {bumped_version} exits 0", f"configure {configured.returncode}, build {rebuilt.returncode}")
            else:
                # Warm the image under the fake first: a cold run fails at
                # the population boot, before the helper handshake.
                fake_protocol_env = {**protocol_env, "CLANKERD_INTERNAL_HYPERVISOR": "fake"}
                warmed = run([cli, "machine", "create", "--name", "ck-protocol", "alpine:3.20", "true"], env=fake_protocol_env, timeout=600)
                expect_ok(warmed, "protocol-warm", "fake create exits 0", fail)
                sudo_run("truncate", "-s", "0", f"/var/log/{helper_log(args.channel)}")
                mismatch = run([cli, "machine", "start", "ck-protocol"], env=protocol_env, timeout=300)
                run([cli, "machine", "rm", "-f", "ck-protocol"], env=fake_protocol_env, timeout=120)
                output = mismatch.stdout + mismatch.stderr
                if mismatch.returncode == 0 or "protocol version mismatch" not in output or f"client {bumped_version}" not in output or f"helper {current_version}" not in output or f"sudo {CHANNELS[args.channel]['cli']} helper install" not in output or "Hypervisor.framework" in output:
                    fail("protocol-mismatch", f"client {bumped_version} helper {current_version} mismatch naming both and sudo remedy, no Hypervisor.framework", f"exit {mismatch.returncode}: {output[-400:]}")
                log_path = Path(f"/var/log/{helper_log(args.channel)}")
                log_text = log_path.read_text(errors="replace") if log_path.is_file() else ""
                if "protocol version mismatch" not in log_text or f"client {bumped_version}" not in log_text or f"helper {current_version}" not in log_text:
                    fail("protocol-mismatch-log", f"helper log names client {bumped_version} and helper {current_version}", log_text[-400:])
        # Restore source and the ad hoc release, then the helper as found.
        protocol_file.write_text(original_protocol)
        configured = run(["cmake", "--preset", args.channel, "-DCLANKERD_INTERNAL_SIGNING_IDENTITY=-"], cwd=source, timeout=300)
        rebuilt = run(["cmake", "--build", "--preset", args.channel, "--target", "release"], cwd=source, timeout=1800)
        if configured.returncode != 0 or rebuilt.returncode != 0:
            fail("protocol-restore", f"release rebuild with protocol {current_version} exits 0", f"configure {configured.returncode}, build {rebuilt.returncode}")
        restore_helper(cli, args.channel, was_protocol, protocol_env, fail)
    finally:
        if protocol_file.read_text() != original_protocol:
            protocol_file.write_text(original_protocol)
        if protocol_state is not None:
            protocol_state.cleanup()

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

    if failures:
        for failure in failures:
            print(failure)
        return 1
    print("verify-package: OK")
    return 0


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
