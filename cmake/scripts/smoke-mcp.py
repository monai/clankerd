#!/usr/bin/env python3
"""Exercise the bundled MCP server using a fresh state directory and a real VM."""
import argparse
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


def smoke(server, state, image):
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
        require(
            {"machine_run", "machine_exec", "machine_exec_result", "machine_ls", "machine_rm"}
            <= tools,
            tools,
        )

        try:
            started = call("machine_run", {
                "image": image, "name": "smoke", "detach": True,
                "cmd": ["/bin/sleep", "600"],
            }, timeout_seconds=300)
            require(started["state"] == "started", started)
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
    args = parser.parse_args()
    signal.signal(signal.SIGALRM, timeout)
    state = Path(tempfile.mkdtemp(prefix="clkmcp-", dir="/tmp"))
    try:
        smoke(args.server, state, args.image)
    except BaseException:
        print(f"Smoke failed. State directory retained at {state}.", flush=True)
        raise
    shutil.rmtree(state)
    print("MCP smoke passed")


if __name__ == "__main__":
    main()
