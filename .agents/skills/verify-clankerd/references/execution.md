# Execution and evidence

## Linux launch and checks

Configure and run existing developer targets.

```sh
mise exec -- cmake --preset default
mise exec -- cmake --build --preset default --target test-code
```

`lint` checks formatting, Clippy and structure; `check` adds the code tests of changed crates; `test-code` runs lint and all ordinary code tests; `test-build` runs the Python build-tool tests; `test-end-to-end` runs the ordinary tests that start programs, and `test-code-superuser` and `test-end-to-end-superuser` the superuser tests with `sudo`. `coverage` is the extended instrumented run. Coverage installs a separate pinned nightly toolchain and writes `build/coverage/coverage.json` and `build/coverage/html/index.html`.

Linux needs liblzma development/linker files and e2fsprogs. `CLANKERD_INTERNAL_TEST_TOOLS`, when set, must contain executable filesystem tools compatible with the test machine. Superuser tests require loop devices and mount permissions. Keep temporary files and build output on the container root filesystem when the workspace is shared.

End-to-end tests execute a local Linux guestd process. They are useful process/protocol checks. They do not boot a native VM. Do not run Docker inside this development container to imitate native clankerd behavior.

## macOS launch and doctor

The operator needs native Apple Silicon macOS, Python 3.12+, Apple's command-line SDK. See the build and helper setup in `README.md`. Build with the same preset used to configure.

```sh
mise exec -- cmake --preset default
mise exec -- cmake --build --preset default --target build
vmctl=build/artifact/darwin-arm64/vmctl-dev
"$vmctl" --version
"$vmctl" --describe-contract
```

Keep `darwin-arm64/` and `linux-arm64/guest-management-environment/` together. Retain the source revision, dirty patch and build output. Version alone does not identify a dirty build. The read-only doctor is version plus contract metadata from that exact executable. Once isolated state is selected, `machine ls --all --output json` checks that it can be read before driving it.

`CLANKERD_STATE_DIR`, `CLANKERD_RUNTIME_DIR` and `CLANKERD_CACHE_DIR` select independent state, sockets and cache. Use short temporary runtime paths for Unix sockets. The network helper picks subnets at first start and treats the Mac's interface subnets and every network it is running as in use, so separate state directories do not prevent native network conflicts. Installing or restarting the system network helper requires administrator authorization. The VM runs as the operator's user.

## Test VM

`clankerd-test` is a macOS 15 arm64 VM driven with the `vmpal_*` tools. It has SIP off, no Xcode, no signing identity, and no nested virtualization, so real boots, signing, and network addresses are not provable there. The dev app runs machines through `CLANKERD_INTERNAL_HYPERVISOR_GUESTD`. Start and SIGINT finish too fast to show transient states.

The repo copy is `$W` (`/Users/agenttest/work/clankerd`). The container's `/workspace` is `/Volumes/My Shared Files/clankerd` in the VM. `$W` has no `.git`.

- Sync from the container with `rsync -a --exclude /build/ --exclude /target/ --exclude /.git/ --exclude /tmp/ "/Volumes/My Shared Files/clankerd/" $W/`.
- Iterate in `$W`, then copy the changed files to the shared folder and commit once in the container.
- If the VM reads an edited shared file stale or truncated even after `touch`, stage it as `tar -cf tmp/push-<n>.tar <paths>` under a fresh name and extract it in `$W`. Always name the paths.
- Build the app in `$W` with `mise exec -- cmake --build --preset default --target roger-roger-app`. Use `--preset stable` for the stable app. The dev app lands in `build/app-dev/Roger Roger Dev.app`.
- Run stories in `$W` with `sh swift/StoryWalk/run.sh [--superuser] swift/StoryWalk/stories/sNN.json ...`. A story edit needs no rebuild. Stories that need administrator rights need `STORYWALK_ADMIN_PASSWORD` in the exec `env`. `s13-channels` passes on the stable app only.
- For a change to stories, `run.sh`, or lint only, run `python3 cmake/scripts/check-stories.py` and the affected stories. Skip the `check` build.
- Run `check` in the container. In the VM it fails at `run-tests.py --changed` because `$W` has no git.
- A story that needs another version bumps it in `$W` and runs `cargo update --workspace --offline`, because builds use `--locked`. Afterwards revert both files and `cmp` them with the shared-folder originals. Use `vmpal_exec`, not `vmpal_exec_admin`, which leaves root-owned files.

Tool habits.

- A `&` job inside `vmpal_exec` dies when the call returns. Start it with `waitSeconds: 0` and read it with `vmpal_exec_result`.
- Take window shots with `vmpal_screenshot` (region, png, maxWidth 2576) and copy the file from the tool-results path. `screencapture` in the VM shows only the wallpaper.
- Screen lock and display sleep are off. If a run reports "no window readable", check for a lock with `vmpal_tree` and sign in with `vmpal_type_password`.
- Do not `find` or `ls` into `~/Desktop`, `~/Documents`, or `~/Downloads`, and do not script System Events or Finder with `osascript`. Each raises a privacy or permission prompt that steals focus from story runs.
- Tables re-sort newest first. Select rows by content, not index.
- Use the images `alpine:3.20` and `busybox:1.36`. `ghcr.io/monai/sandbox:full` cannot be pulled, and `debian:trixie` cannot be created on the case-insensitive volume.
- The VM disk limit is 80 GB. Above 70 GB used, raise the limit with `vmpal_update_vm` while the VM is shut down. The VM has no snapshots.
- Evidence tars made in the VM carry macOS xattr warnings. Ignore them.

A full container disk freezes the VM (tools disconnect, the display goes black). Before a long VM run, delete old `tmp/push-<n>.tar` files by name and `build/cmake-Linux/cargo/build/debug/incremental`. To recover a frozen VM, free the space, run `vmpal_stop_vm` with force, then `vmpal_start_vm`. Type the password at "verify startup disk" and at the login screen with `vmpal_act` and `lockScreen`. `/tmp` is empty afterwards.

## Network helper

After building with the selected preset, install the matching helper with
`sudo <artifact>/vmctl[-dev] helper install`; stop development VMs first. `helper`
(`install`, `status`, `uninstall`) is a contract resource, so MCP exposes it too. `verify-network-helper`
attaches two machines to one host-only network and checks the packet socket,
gateway ARP, that a disconnect frees only its own interface, and that the
machine can attach again, on 192.168.231.0/24. Ensure that subnet is unused by unrelated vmnet networks.
It does not establish guest connectivity, Shared Internet or bridging.

Helper-failure probes require an idle or isolated host because helper termination
interrupts all clients. Existing machines need stop/start;
restarting the helper alone does not reconnect them. No stable executable recovery
journey exists yet.

## Drive

The prototype lifecycle scaffold is `crates/clankerd-tests/tests/vmctl/native_verification.rs`. Its stable target builds the signed bundle and runs the ignored Rust journey from the end-to-end test executable.

```sh
mise exec -- cmake --build --preset default --target verify-host-lifecycle
```

CMake sets `OUT` to the signed artifact directory. `IMAGE` defaults to
`ghcr.io/monai/clankers:slim`. The lifecycle test checks PID 1, process
visibility, exec termination and rejection, inspect and logs, disk persistence,
graceful stop, timeout escalation, and machine removal.

Each CLI command has a 180-second deadline. On timeout, the runner kills the
command group. The parallel starts and stops in the networking test have no
deadline. Check `cleanup.json` for the VM removal result.

### Networking

`verify-host-networking` builds the signed bundle and runs one ignored
journey (`networking_check_reports_address_timing_reuse_and_idle_silence`
in `crates/clankerd-tests/tests/vmctl/native_verification.rs`). It needs the network
helper installed from the same bundle (see [Network helper](#network-helper);
installation requires administrator authorization) and registry access for
`IMAGE` (default `ghcr.io/monai/clankers:slim`). It uses a fresh
evidence/state directory and removes only the machines and networks it
registered, all named `net-*`. On Linux the target fails with a reason instead
of running: Linux tests cannot show boot timing, DHCP behaviour or real
traffic.

```sh
mise exec -- cmake --build --preset default --target verify-host-networking
```

Checks, in the order they run. Each prints lines that start with
`networking <check>:`.

| Check | What it does | What it requires |
| --- | --- | --- |
| `restart` | Stops the only machine of a shared network and starts it at once. | The network keeps the subnets saved by the first start. |
| `none` | Runs a `--network none` machine. | A connection to 1.1.1.1:443 fails, only `lo` has addresses, and exec and logs work. |
| `starts` | Stops and starts one `none` machine 20 times. | Every start succeeds. |
| `parallel` | Five rounds of two new shared networks started together. | Both start, with different IPv4 and IPv6 subnets. |
| `replaced` | Stops the machine on network A, gives A's IPv6 subnet to network B as `--subnet`, then starts A again. | A starts with another IPv6 subnet. |
| `stop-both` | Eight rounds: two machines on one network stop together, then one starts at once. | Every stop and start succeeds. |
| `dead` | The workload writes its IPv4 addresses to a file as its first action. | There are none: the workload starts before the network answers. |
| `shared` | Times the first IPv4 and non-link-local IPv6 address on `eth0` from just before `machine run`. | Both appear within 60s. |
| `reuse` | Restarts that machine and compares its IPv4 address with the earlier one. | An IPv4 address within 60s. Reuse is reported, not required. |
| `idle` | Waits 5s, then reads `/proc/net/tcp` and `/proc/net/tcp6`. | No established TCP connection to a non-loopback address. UDP and ICMP are not checked. |
| `traffic` | Connects to 1.1.1.1:443 and resolves `example.com`. | Both succeed. |
| `flush-dev-eth0` | Removes the IPv4 address from `eth0` and waits 10s. | Nothing. Reports whether an address came back. |
| `host-only` | Times the addresses on a host-only network. | IPv4 within 60s. Without a non-link-local IPv6 address within 10s after it, prints a skip for IPv6. |
| `release` | Runs, stops and removes seven machines in turn on a shared /29 network. | Each gets an IPv4 address within 60s. |

The test uses the chosen subnets `172.16.26.0/24`, `fd26::/64` and
`172.16.27.0/29`, so they must be free. Bridged networks have no check. A
failure shows what was expected and what happened.

Return the Cargo exit status and the printed `/tmp/clankerd-verification-*`
directory for either test. It contains numbered commands, results, streams,
console output, cleanup status, and source and artifact identity. The parallel
starts and stops are not among the numbered commands. The manifest
records the revision, tracked patch digest, and binary digest separately.
Build the bundle from the recorded checkout and patch.

### Foreground Docker

Build the signed bundle and push the [DinD fixture](../../../../images/dind/README.md).
Set `DIND_IMAGE` to the pushed reference. For an HTTP registry, set
`DIND_INSECURE_REGISTRY` to its address. The test loads an ARM64 image archive
from the host to avoid a guest registry pull.

```sh
inner_archive="$(mktemp /tmp/clankerd-hello-world.XXXXXX)"
docker pull --platform linux/arm64 hello-world:latest
docker save -o "$inner_archive" hello-world:latest

DIND_INNER_IMAGE_ARCHIVE="$inner_archive" \
OUT="$PWD/build/artifact" CARGO_TARGET_DIR="$PWD/build/cmake-Darwin/cargo/build" mise exec -- python3 cmake/scripts/run-tests.py cargo native \
  vmctl::native_verification::foreground_dockerd_runs_as_workload_pid_one_and_stops_cleanly --exact --ignored --nocapture --test-threads=1
```

The test checks foreground `dockerd` at PID 1, Unix socket readiness,
an inner container, and a clean workload exit through `vmctl stop`.

`test-native` builds signed artifacts and checks bind semantics serially.
Broader storage, networking, recovery, distribution, bridge, and interactive
terminal checks need separate evidence.
```sh
mise exec -- cmake --build --preset default --target test-native
```

Interactive PTY observations require a terminal or maintained PTY fixture. A noninteractive stdout assertion does not establish terminal resize or signal behavior. Networking checks need actual peer services. Shared Internet and bridged LAN checks must state external connectivity prerequisites. Docker/Compose verification runs only inside a real clankerd VM using `images/dind/README.md`.

## Evidence and cleanup

Retain source and artifact identity, selected groups, prerequisites, command argv, exit status, stdout, stderr, before/after resource inspection and relevant console logs. For file promises, retain observed content and metadata. For reachability promises, retain client results and server observations. Keep evidence outside removable state/cache/runtime directories.

Remove only named machines, networks and volumes created by the journey through the public API. Stop or force-remove owned machines before removing their networks and volumes. Collect logs before machine removal. Explicit volume removal destroys its data. Check cleanup results; deleting a scratch directory alone does not establish that native processes or network attachments ended. Leave unrelated machines and host firewall settings untouched.

After cleanup, verify evidence still exists. Report native groups as unverified until the operator returns actual execution results. This draft has no measured runtime budgets and makes no claim that planned host assertions passed.
