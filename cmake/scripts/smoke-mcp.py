#!/usr/bin/env python3
"""Boot a VM through MCP, run a guest command, and remove the VM."""
import argparse
from ipaddress import IPv4Network
import itertools
import json
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time


def timeout(_signum, _frame):
    raise TimeoutError("Timed out waiting for an MCP response")


def require(condition, value):
    if not condition:
        raise RuntimeError(value)


def smoke(server, state, image, host_only_subnet=None):
    process = subprocess.Popen(
        [str(server.resolve()), "--state-dir", str(state)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8",
    )
    ids = itertools.count(1)

    def send(message):
        process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        process.stdin.flush()

    def request(method, params, timeout_seconds=30):
        request_id = next(ids)
        send({"id": request_id, "method": method, "params": params})
        signal.alarm(timeout_seconds)
        try:
            while line := process.stdout.readline():
                response = json.loads(line)
                if response.get("id") == request_id:
                    require("result" in response, response)
                    return response["result"]
            raise RuntimeError(f"MCP server closed stdout during {method}")
        finally:
            signal.alarm(0)

    def call(name, arguments, timeout_seconds=30):
        result = request("tools/call", {"name": name, "arguments": arguments}, timeout_seconds)
        require(not result.get("isError"), result)
        return result["structuredContent"]

    try:
        info = request("initialize", {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "clankerd-smoke", "version": "1"},
        })
        require(info["serverInfo"]["name"] == "clankerd-mcp", info)
        send({"method": "notifications/initialized"})
        tools = {tool["name"] for tool in request("tools/list", {})["tools"]}
        required_tools = {
            "machine_run", "machine_exec", "machine_exec_result", "machine_ls", "machine_rm",
        }
        if host_only_subnet is not None:
            required_tools.update({
                "machine_inspect", "network_create", "network_inspect", "network_ls", "network_rm",
            })
        require(required_tools <= tools, tools)

        network_name = "smoke-host-only"
        run_args = {
            "image": image, "name": "smoke", "detach": True,
            "cmd": ["/bin/sleep", "600"],
        }
        try:
            if host_only_subnet is not None:
                subnet = {
                    "address": str(host_only_subnet.network_address),
                    "prefix_len": host_only_subnet.prefixlen,
                }
                created = call("network_create", {
                    "name": network_name, "mode": "host-only", "subnet": [str(host_only_subnet)],
                })
                require(created["result"][0]["success"], created)
                inspection = call("network_inspect", {"names": [network_name]})
                network, = inspection["result"]
                require(
                    network["name"] == network_name and network["mode"] == "host-only"
                    and network["ipv4"] == {"subnets": [subnet]}
                    and network["ipv6"] is None,  # the subnet alone selects IPv4
                    inspection,
                )
                network_id = network["id"]
                run_args["network"] = network_name

            started = call("machine_run", run_args, timeout_seconds=300)
            require(started["state"] == "started", started)
            if host_only_subnet is not None:
                inspection = call("machine_inspect", {"machines": ["smoke"]})
                machine, = inspection["result"]
                config = machine["host_config"]
                # The mode and subnets live on the network record; the
                # machine holds only the network's ID.
                require(config["virtual_network"] == network_id, inspection)
            result = call("machine_exec", {
                "machine": "smoke", "cmd": ["/bin/sh", "-c", "printf smoke-ok"],
                "wait_seconds": 0, "timeout_seconds": 30,
            })
            job = result["job_id"]
            require(job, result)
            deadline = time.monotonic() + 40
            while True:
                result = call("machine_exec_result", {"job_id": job})
                if result["state"] != "running":
                    break
                require(time.monotonic() < deadline, result)
                time.sleep(0.1)
            require(result["state"] == "exited" and result["exit_code"] == 0, result)
            require(result["stdout"]["text"] == "smoke-ok", result)
        finally:
            if call("machine_ls", {"all": True})["result"]:
                removed = call("machine_rm", {"machines": ["smoke"], "force": True})
                require(removed["result"][0]["success"], removed)
            remaining = call("machine_ls", {"all": True})
            require(not remaining["result"], remaining)
            if host_only_subnet is not None:
                networks = call("network_ls", {})["result"]
                if any(network["name"] == network_name for network in networks):
                    removed = call("network_rm", {"names": [network_name]})
                    require(removed["result"][0]["success"], removed)
                remaining = call("network_ls", {})
                require(
                    not any(network["name"] == network_name for network in remaining["result"]),
                    remaining,
                )
    finally:
        try:
            process.stdin.close()
            process.wait(timeout=10)
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            process.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path, help="path to bundled clankerd-mcp")
    parser.add_argument("--image", default="debian:trixie")
    parser.add_argument(
        "--host-only-subnet", type=IPv4Network, help="unused subnet for a named host-only network",
    )
    args = parser.parse_args()
    signal.signal(signal.SIGALRM, timeout)
    state = Path(tempfile.mkdtemp(prefix="clkmcp-", dir="/tmp"))
    try:
        smoke(args.server, state, args.image, args.host_only_subnet)
    except BaseException:
        print(f"MCP test failed. Inspect the saved state in {state}.", flush=True)
        raise
    shutil.rmtree(state)
    print("MCP smoke passed")


if __name__ == "__main__":
    main()
