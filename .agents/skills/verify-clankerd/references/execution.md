# Execution and evidence

## Linux launch and checks

Configure and run existing developer targets.

```sh
mise exec -- cmake --preset default
mise exec -- cmake --build --preset default --target test lint
```

Use `test-build` for Python build contracts and `test-linux` for the Linux Rust workspace independently. `coverage` is the extended instrumented run. Coverage installs a separate pinned nightly toolchain and writes `build/coverage/coverage.json` and `build/coverage/html/index.html`.

Linux needs liblzma development/linker files and e2fsprogs. `CLANKERD_TEST_TOOLS`, when set, must contain executable filesystem tools compatible with the test machine. Privileged ext4 tests require loop devices and mount permissions as well as root. Keep temporary files and build output on the container root filesystem when the workspace is shared.

Guest integration tests execute a local Linux guestd process. They are useful process/protocol checks. They do not boot a native VM. Do not run Docker inside this development container to imitate native clankerd behavior.

## macOS launch and doctor

The operator needs native Apple Silicon macOS, Python 3.12+, Apple's command-line SDK, libkrun, libkrunfw and liblzma. See the build and helper setup in `README.md`. Configure `default` for existing native library paths or `homebrew` for Homebrew discovery. Build with the same preset used to configure.

```sh
mise exec -- cmake --preset default
mise exec -- cmake --build --preset default --target build
vmctl=build/artifact/darwin-arm64/vmctl
"$vmctl" --version
"$vmctl" --describe-contract
```

Keep `darwin-arm64/` and `linux-arm64/guest-management-environment/` together. Retain the source revision, dirty patch and build output. Version alone does not identify a dirty build. The read-only doctor is version plus contract metadata from that exact executable. Once isolated state is selected, `machine ls --all --output json` checks that it can be read before driving it.

`CLANKERD_STATE_DIR`, `CLANKERD_RUNTIME_DIR` and `CLANKERD_CACHE_DIR` select independent state, sockets and cache. Use short temporary runtime paths for Unix sockets. The network helper picks subnets at first start and treats the Mac's interface subnets and every network it is running as in use, so separate state directories do not prevent native network conflicts. Installing or restarting the system network helper requires administrator authorization. The VM runs as the operator's user.

## Network helper

After building with the selected preset, install the matching helper with
`install-network-helper`; stop development VMs first. `verify-network-helper`
checks packet descriptors, gateway ARP, owner disconnect and stale-generation
safety on 192.168.231.0/24. Ensure that subnet is unused by unrelated vmnet networks.
It does not establish guest connectivity, Shared Internet or bridging.

Helper-failure probes require an idle or isolated host because helper termination
interrupts all clients. Existing machines need stop/start;
restarting the helper alone does not reconnect them. No stable executable recovery
journey exists yet.

## Drive

The prototype lifecycle scaffold is `crates/vmctl/tests/native_verification.rs`. Its stable target builds the signed bundle and runs the ignored Rust journey directly through Cargo.

```sh
mise exec -- cmake --build --preset default --target verify-host-lifecycle
```

CMake sets `OUT` to the signed artifact directory. `IMAGE` defaults to
`ghcr.io/monai/clankers:slim`. The lifecycle test checks PID 1, process
visibility, exec termination and rejection, inspect and logs, disk persistence,
graceful stop, timeout escalation, and machine removal.

Each CLI command has a 180-second deadline. On timeout, the runner kills the
command group. Check `cleanup.json` for the VM removal result.

### Networking

`verify-host-networking` builds the signed bundle and runs one ignored
journey (`networking_check_reports_address_timing_reuse_and_idle_silence`
in `crates/vmctl/tests/native_verification.rs`). It needs the network
helper installed from the same bundle (see [Network helper](#network-helper);
installation requires administrator authorization) and registry access for
`IMAGE` (default `ghcr.io/monai/clankers:slim`). It uses a fresh
evidence/state directory and removes only the machines and networks it
registered (`net-shared`, `net-hostonly`, `net-restart`,
`net-avoid-first`, `net-avoid-second`, `net-dead`, `net-shared-check`,
`net-host-check`, and their machines). On Linux the target fails with a reason instead of
running: Linux tests cannot show boot timing, DHCP behaviour or real
traffic.

```sh
mise exec -- cmake --build --preset default --target verify-host-networking
```

Checks, each reported on one line and quiet otherwise:

1. **Dead network.** Fixture, defined explicitly: no CLI seam creates a
   permanently unanswered DHCP server at this base, so a machine on a
   fresh shared network is started and `exec` runs immediately, with no
   wait for any address. Boot and exec must not be gated on an address.
2. **Address timing.** Polling `machine inspect` `network_status.address_details`
   (eth0 only) from just before `machine run`. Shared requires an IPv4
   address and a non-link-local IPv6 address within 60s and prints both
   timings and addresses. Host-only requires IPv4 within 60s; a
   non-link-local IPv6 address gets a 10s grace after IPv4, then the
   result is a skip, not a failure — host-only networks have no
   helper-chosen IPv6 yet (ticket 13), so only link-local may appear.
   Link-local arrival is printed separately.
3. **IPv4 reuse.** The shared machine's IPv4 address is recorded, the
   machine is stopped and restarted, and the new IPv4 address is polled
   (60s). The result reports `reused=true|false` with both addresses;
   reuse is reported, not asserted, because macOS may hold a released
   address.
4. **Idle machine.** After a restart the guest workload is only `sleep`.
   An exec waits 5s, then scans `/proc/net/tcp{,6}` for an ESTABLISHED
   (state `01`) socket with a non-loopback, non-unspecified remote. That
   is indirect proof for persistent TCP only; it does not assert UDP
   (DHCP is the guest's own address setup) or ICMP, and it does not
   rely on a probe field (there is none after ticket 04).
5. **IPv6 when macOS omits the subnet.** No inspect/CLI seam distinguishes
   macOS omitting the IPv6 subnet from reporting it: ticket 03 makes a
   missing subnet granted and logs it only inside the helper daemon.
   The shared IPv6 line therefore reports `ipv6-omitted-subnet: unknown`
   and claims IPv6 works, without claiming the omitted case was
   exercised. No field was added for this.

6. **Avoiding a subnet already in use.** Two shared networks are
   started, the first staying running, and their saved routable IPv4
   and IPv6 subnets must differ. This compares two live networks, so
   it does not assume a fixed subnet such as `192.168.231.0/24` is
   free. A separate restart check confirms subnets are empty at
   creation, saved after the first start, and kept after a restart.

A failure shows what failed, what was expected and what happened (the
poll reports all three families' first-seen values). A skipped check
says why. Return the Cargo exit status and the evidence directory, as
for the lifecycle journey.

Return the Cargo exit status and the printed `/tmp/clankerd-verification-*`
directory for either test. It contains numbered commands, results, streams,
console output, cleanup status, and source and artifact identity. The manifest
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
OUT="$PWD/build/artifact" mise exec -- cargo test --locked -p vmctl --test native_verification -- \
  foreground_dockerd_runs_as_workload_pid_one_and_stops_cleanly --exact --ignored --nocapture --test-threads=1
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
