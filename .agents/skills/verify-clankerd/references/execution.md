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

Keep `darwin-arm64/` and `linux-arm64/management/` together. Retain the source revision, dirty patch and build output. Version alone does not identify a dirty build. The read-only doctor is version plus contract metadata from that exact executable. Once isolated state is selected, `machine ls --all --output json` checks that it can be read before driving it.

`CLANKERD_STATE_DIR`, `CLANKERD_RUNTIME_DIR` and `CLANKERD_CACHE_DIR` select independent state, sockets and cache. Use short temporary runtime paths for Unix sockets. Native subnet allocation checks the selected state directory; separate state directories do not prevent native network conflicts. Installing or restarting the system network helper requires administrator authorization. The VM runs as the operator's user.

## Network helper

After building with the selected preset, install the matching helper with
`install-network-helper`; stop development VMs first. `verify-network-helper`
checks packet descriptors, gateway ARP, owner disconnect and stale-generation
safety on 192.168.231.0/24. Ensure that subnet is unused by unrelated vmnet networks.
It does not establish guest connectivity, PF isolation, Shared Internet or bridging.

Helper-failure probes require an idle or isolated host because helper termination
interrupts all clients. Check saved PF evidence after failed release and confirm
startup refuses requests until recovery succeeds. Existing machines need stop/start;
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
