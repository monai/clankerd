# clankerd

A Rust library, CLI and MCP server for running Linux virtual machines from OCI
container images on Apple Silicon Macs. It uses libkrun and the stock libkrunfw kernel.
Each machine gets its own Linux kernel, root disk and guest init
process. You can run commands, share Mac directories, attach persistent volumes
and connect machines through virtual networks.

## Build and install

Requires **Apple Silicon macOS**, Apple's command-line tools, Python 3.12+,
mise and Homebrew's libkrun and libkrunfw. The programs load libkrun from
`/opt/homebrew/opt/libkrun/lib`, whatever version Homebrew has:

```sh
# Skip if Apple's command-line tools are installed.
xcode-select --install
brew install libkrun libkrunfw
mise install
mise exec -- cmake --preset dev
mise exec -- cmake --build --preset dev --target build
```

For the stable channel, use the `stable` preset instead of `dev`. See
[Channels](#channels) for artifact directories and release targets.

Stop development VMs before installing the **network helper**, the system LaunchDaemon required for networking. Install it from the built `vmctl` (or `vmctl-dev`); it finds its helper next to itself, in a build tree, an extracted archive or an app bundle. Installation requires root and replaces any installed helper of the same channel:

```sh
sudo build/artifact-dev/darwin-arm64/vmctl-dev helper install
build/artifact-dev/darwin-arm64/vmctl-dev helper status
build/artifact-dev/darwin-arm64/vmctl-dev helper status --output json
```

`helper status` reports whether the helper is installed and running, its installed version, this binary's version and whether they match. `sudo … helper uninstall` removes only this channel's helper. `helper` is a contract resource like `machine` or `volume`: `clankerd-mcp` exposes `helper_install`, `helper_status` and `helper_uninstall`, and `helper status` prints a table by default. `uninstall` stops and removes only this channel's helper and plist.

### Channels

The CMake variable `CKBUILD_CHANNEL` (`stable` or `dev`; the presets set it)
selects the channel. `CMakeLists.txt` defines each channel's program names,
helper label/Mach service/log, state/cache/runtime directory names, the
automatic IPv4 pool, signing prefix and Roger Roger bundle ID, and writes them
to `channels.json` in the build folder. Cargo build scripts read that file
(`crates/clankerd-network-ipc/src/channel.rs` exposes the names to Rust).
The `dev` and `stable` presets build both channels side by side:

```sh
mise exec -- cmake --preset dev && mise exec -- cmake --build --preset dev --target build
mise exec -- cmake --preset stable && mise exec -- cmake --build --preset stable --target build
```

Artifact directories:

- dev: `build/artifact-dev/darwin-arm64/` — `vmctl-dev`, `clankerd-mcp-dev`
- stable: `build/artifact-stable/darwin-arm64/` — `vmctl`, `clankerd-mcp`
- `default` (dev): `build/artifact/darwin-arm64/` — `vmctl-dev`, `clankerd-mcp-dev`

### Release, bundle and verification targets

These CMake targets are macOS-only and use the `dev` or `stable` preset:

- `release` builds one channel's headless archive tree, `.tar.gz`, `.sha256`
  files and `sha256.sum` under `build/release-<channel>/`.
- `bundle-payload` stages one channel's Roger Roger app-bundle payload
  (`Contents/Helpers/`, `Contents/Resources/`) under
  `build/bundle-<channel>/`.
- `verify-package` is one command for a full packaging check. From the
  `stable` preset it builds both channels' `release` and `bundle-payload`
  outputs, then checks both layouts of both channels: version/channel,
  machine flows under `CLANKERD_INTERNAL_HYPERVISOR_GUESTD` for dev (with exec,
  volumes, networks and images), real boots failing with a `Hypervisor.framework` error,
  side-by-side state and helpers, helper install/status/reinstall/uninstall,
  archive and bundle contents, signatures, entitlements, checksums, a bad
  signing identity, notarization without credentials and
  symlinked CLIs. Run it as a non-root user with passwordless sudo (it uses
  `sudo -n` for the root steps), with neither helper installed and no
  `/usr/local/bin/vmctl` or `vmctl-dev`. It prints only `verify-package: OK` on
  success and one `FAIL <check>: expected …, got …` line per failure.
- `lint-generated` regenerates the `clankerd-ffi` source with the codemod
  into a temporary directory and fails, naming the differing files, if the
  committed generated code is stale. It runs as part of `lint` on Linux and
  macOS.
- `verify-ffi-smoke` builds the typed `clankerd-ffi` static library, generates
  the UniFFI Swift bindings and builds the `ClankerdFFI` Swift package with
  `swift build` only (no `xcodebuild`).

```sh
mise exec -- cmake --build --preset stable --target release
mise exec -- cmake --build --preset stable --target bundle-payload
mise exec -- cmake --build --preset stable --target verify-package
mise exec -- cmake --build --preset default --target lint-generated
mise exec -- cmake --build --preset stable --target verify-ffi-smoke
```

To make a release, set the workspace version in `Cargo.toml` (and `Cargo.lock`), merge to `main` and wait for its CI run to pass. Every `main` run builds the `stable` channel's headless `.tar.gz` archive, `Roger-Roger-X.Y.Z.zip` (the ad hoc signed `Roger Roger.app`) and `SHA256SUMS`, and keeps them as the `release` artifact for 90 days. Then tag that commit `vX.Y.Z`, matching the version, and push the tag. The tag run builds nothing: it downloads the artifact of the successful `main` run for the tagged commit and publishes it as a GitHub release. It fails if that commit has no successful `main` run or the artifact has expired (merge a new commit and tag that).

Installing or uninstalling the network helper requires administrator access. Restarting, replacing, or crashing the helper interrupts networking for every running machine using it; stop/start those machines to restore networking.

## Remove

To remove an extracted archive, uninstall this channel's helper first, then delete only this channel's files:

```sh
sudo <prefix>/bin/vmctl[-dev] helper uninstall
rm -f <prefix>/bin/vmctl[-dev] <prefix>/bin/clankerd-mcp[-dev]
rm -rf <prefix>/libexec/<channel-dir> <prefix>/share/<channel-dir>
```

Uninstall removes only this channel's helper; deleting only this channel's files leaves the other channel intact when both were extracted into the same prefix.

Machine state, caches and runtime files are kept unless you delete them separately.

## Run a machine

```sh
vmctl=build/artifact-dev/darwin-arm64/vmctl-dev
"$vmctl" machine create --name sandbox debian:trixie
"$vmctl" machine start sandbox
"$vmctl" machine exec -it sandbox /bin/bash
# Exit the guest shell before continuing.
"$vmctl" machine stop sandbox
"$vmctl" machine start sandbox
"$vmctl" machine stop sandbox
"$vmctl" machine rm sandbox
```

`create` saves a machine without booting it. `start` boots it and runs the image
command once. Foreground `run` streams the image command's output, removes the
machine when the command exits, and returns its exit code. Named volumes survive.
`run -d` returns after startup and leaves the machine available until you remove it.
`exec -it` opens a separate interactive session.

In a foreground run, the first Ctrl-C sends SIGINT to the workload. Press Ctrl-C
again to force-remove the machine and return exit code 130.

### Upgrade a machine's image

This example upgrades an existing machine named `sandbox`.

```sh
"$vmctl" machine stop sandbox
"$vmctl" image pull debian:trixie
"$vmctl" machine reimage sandbox debian:trixie
"$vmctl" machine start sandbox
```

Reimage replaces the root disk and keeps named volumes.

### Remove cached images

`vmctl image ls` shows short IDs. Add `--no-trunc` or `--output json` for full digests.

- `vmctl image rm REFERENCE` removes one cached reference.
- `vmctl image rm ID` removes an image with at most one reference.
- `vmctl image rm -f ID` removes an image and all its references.

Removing the last reference also removes the cached base disk and layers that
no other cached image uses. Existing machines keep their root disks.

### Share files and keep data

From the directory you want to share:

```sh
"$vmctl" machine run -d --name dev --cpus 2 --memory 2G \
  -v "$PWD:/workspace" -v data:/data debian:trixie
"$vmctl" machine exec -it dev /bin/bash
```

`-v /host/path:/guest/path` shares a Mac directory through virtio-fs.
`-v NAME:/guest/path` attaches a named Linux volume, creating it when needed.
On the first start with that attachment, clankerd copies the contents of
`/guest/path` from the root disk into an empty volume. Later starts do not
copy again.

Volumes survive machine removal and image changes. `vmctl volume rm NAME`
explicitly deletes their data.

Bind mounts default to simplified permissions: files appear owned by the guest
user, `chown` does not persist ownership, and `chmod` changes Mac permissions.
Use `--mount type=bind,source=./src,target=/src,semantics=complete` to preserve
Linux ownership and permissions in host extended attributes.

### Connect machines

```sh
"$vmctl" network create --mode shared team
"$vmctl" machine run -d --name worker --network team debian:trixie
"$vmctl" network inspect team
```

Every network has both IP families. Machines join the `default` network when
no `--network` is given; clankerd creates it, shared, on first use. Networks
are stored by ID, and a machine's record holds its network's ID. Choose
`host-only` for host and peer access without built-in Internet access. Create a
`bridged` network with `--bridge-interface en0` to join the physical LAN.
Use `--network none` for a machine with no network interface; it still runs,
and exec, logs, stop, mounts and sockets work on it.

Choose a network's subnets with `--subnet`, at most once for each family:

```sh
"$vmctl" network create --subnet 192.168.120.0/24 --subnet fd42:1::/64 lab
```

An IPv4 subnet is an aligned RFC 1918 prefix from /8 to /30; an IPv6
subnet is an aligned /64 from `fd00::/8`. A `--subnet` for one family leaves
the other automatic. In MCP, `subnet` is an array with the same entries.
The network helper picks automatic subnets when the network first starts,
avoiding subnets already in use on the Mac. The network keeps them between
starts, and the helper replaces one that has since been taken. A host-only
network gets no automatic routable IPv6 subnet, only the link-local one.

A chosen subnet that is already in use fails the start with an error naming
the subnet and what uses it. Two networks may hold the same chosen subnet,
but they cannot run at the same time. If macOS does not provide the requested
IPv6 subnet, the start fails. A chosen IPv6 subnet on a host-only network is
accepted at creation and fails at start; create such a network without an
IPv6 `--subnet`. Bridged networks take no `--subnet`: the LAN supplies the
addresses.

Change network membership with `vmctl machine update --network NAME MACHINE`
while the machine is stopped. Remove a virtual network after all machines leave it. Cross-network access
follows macOS routing and firewall policy.

Use `"$vmctl" --help` and `"$vmctl" machine run --help` for commands and flags.
Machine and image actions also have shortcuts such as `vmctl create`,
`vmctl ps`, and `vmctl images`.
For scripts, `"$vmctl" machine ls --output json` returns structured output;
`"$vmctl" --describe-contract` exports command metadata and result schemas.

## Run the MCP server

`clankerd-mcp` is part of the signed Mac bundle. Configure your MCP client to
launch it over stdio. By default, it manages the same machines as `vmctl`.
To use a separate workspace, set `CLANKERD_STATE_DIR` or pass `--state-dir`
to override it. Use a short absolute path because macOS limits Unix socket
path lengths.

```sh
/absolute/path/to/build/artifact-dev/darwin-arm64/clankerd-mcp-dev --state-dir /tmp/clankerd-team
```

With `--state-dir`, machine state, runtime sockets and the image cache live
under that directory. To manage the same machines from the CLI, point
`vmctl` at the same state directory with no runtime or cache overrides.

```sh
"$vmctl" --state-dir /tmp/clankerd-team machine ls --all
```

For a remote Mac, use `ssh` as the client's executable and pass the server
command as its arguments. The SSH session must leave stdio available for MCP
JSON-RPC and run without a terminal.

```sh
ssh -T mac-host /absolute/path/to/build/artifact-dev/darwin-arm64/clankerd-mcp-dev --state-dir /tmp/clankerd-team
```

Give access only to clients you trust with the Mac account running the server.
Clients can mount host paths accessible to that account and expose guest services
on host ports. The state directory scopes machine resources and provides no
host filesystem or network access controls.

Use `tools/list` to discover command schemas. A detached `machine_run` starts
a machine for later commands. `machine_exec` takes a command array and captures
stdout, stderr and the exit status. Set `wait_seconds` to zero for a job ID
immediately. A command that exceeds the wait window also returns a job ID.
Pass it to `machine_exec_result` to poll or pass `cancel: true` to request
cancellation. Use each stream's `next_offset` as its next input offset to
receive only new retained bytes. The response includes a truncation flag.
Use `timeout_seconds` to bound guest execution. Job IDs belong to the running
server process and completed results expire.

## How it works

```mermaid
flowchart TB
    subgraph host["Mac host"]
        CLI["vmctl · CLI"] --> Engine["libclankerd · machine API"]
        App["Your Rust application"] --> Engine
        Engine --> Store["Saved state, image cache and disks"]
        Engine -->|starts one per machine| VM["clankerd-vmspawn · VM helper"]
        VM --> FFI["libkrun-sys → libkrun + libkrunfw"]
        Engine --> Net["clankerd-network · vmnet"]
        Net <-->|Ethernet relay| VM
    end
    subgraph guest["Linux machine"]
        Init["clankerd-guestd · PID 1"] -->|starts and supervises| Work["Workload PID 1 · ENTRYPOINT and CMD"]
        Work --> Root["Image root disk and named volumes"]
    end
    FFI -->|boots| Init
    Engine <-->|control and streams via VM helper + vsock| Init
    Net <-->|virtual Ethernet via VM helper| Work
```

1. **Create:** the library pulls and caches the image, prepares a machine root
   disk and saves the configuration.
2. **Start:** the VM helper boots Linux. Guestd prepares mounts, brings the
   network interface up and starts the DHCP client in the background, then
   starts the image's `ENTRYPOINT`/`CMD`. The workload starts once its
   interface exists; addresses may arrive later, so a slow or dead network
   does not delay or fail the start. The guest management environment is
   separate from the workload filesystem, so images need no clankerd tools.
3. **Use:** the CLI sends commands to guestd through a host Unix socket and
   vsock, a host-to-guest channel. `clankerd-proto` defines the shared messages
   and stream formats. The VM helper owns forwarding and survives CLI exit.
4. **Stop:** guestd shuts down the machine. Saved configuration, the machine
   disk and named volumes remain for the next start.

The command resolved from `ENTRYPOINT` and `CMD` runs as PID 1 in the workload's
PID namespace. When it exits, Linux ends the remaining workload processes.
Active exec sessions close and new exec requests fail. The machine stays up.
Use `vmctl inspect` for the workload exit code and `vmctl logs` for console output.
Stop and start the machine to boot a fresh workload with the same disk and mounts.
A crashed machine stays `dead` until you start it again.

## Project structure

All Rust components live under `crates/`:

| Path | Responsibility |
| --- | --- |
| `crates/vmctl/` | CLI output and interactive command handling |
| `crates/clankerd-commands/` | Shared command definitions and execution |
| `crates/clankerd-mcp/` | MCP stdio tools, structured results and exec jobs |
| `crates/libclankerd/` | Public `Engine` and `MachineHandle` APIs; lifecycle, images, disks, volumes, networks and exec |
| `crates/clankerd-vmspawn/` | Per-machine host process; boots libkrun, relays guest traffic and owns forwarding |
| `crates/clankerd-guestd/` | Linux PID 1; boot setup, workloads, exec sessions and shutdown |
| `crates/clankerd-proto/` | Host/guest messages, VM launch specifications and stream codecs |
| `crates/clankerd-network/` | Mac networking helper for Apple vmnet attachments |
| `crates/libkrun-sys/` | Rust bindings and boot configuration for libkrun |
| `cmake/` | Build graph and locked guest distribution inputs |
| `crates/clankerd-guestd/rootfs/` | Guest management environment policy |
| `crates/test-support/` | Shared test support code |
| `cmake/tests/` | Build-contract tests |
| `images/` | Docker image recipes and startup helpers for running Docker inside a machine |
| `docs/` | Agent conventions and architectural decisions |

Within `libclankerd/src/`, start with `engine.rs` and `machine.rs` for lifecycle,
`images.rs` and `rootdisk.rs` for image preparation, `network/` for connectivity,
and `guest.rs` for guest communication. Code tests sit next to the code in
`src/`; end-to-end tests sit in `crates/clankerd-tests/tests/`, one folder per
crate. Tests that need superuser access sit in a `superuser` subgroup: `mod tests::superuser`
and `crates/clankerd-tests/tests/<crate>/superuser/`.

## Develop and test

Linux supports guest builds and developer tests; running VMs requires macOS.

```sh
mise exec -- cmake --preset default
mise exec -- cmake --build --preset default --target test-code
```

`test-code` runs formatting, Clippy and structure checks and the ordinary Rust code
tests. `test-build` runs the Python build-tool tests and `test-end-to-end` the ordinary
end-to-end tests. The superuser tests run in their own processes with `sudo`:
`test-code-superuser` and `test-end-to-end-superuser`. C formatting uses the clang-format version pinned in `mise.toml`
(installed with `mise install`). To format the C sources and headers, run:

```sh
mise exec -- cmake --build --preset default --target format-c
```

`lint-c-format` checks C formatting without modifying files and is included in
`lint` on Linux and macOS. Linux needs liblzma development files and e2fsprogs; privileged
filesystem tests also need root, loop devices and mount permissions.
For Linux coverage, run the `coverage` CMake target. Reports are written to
`build/coverage/coverage.json` and `build/coverage/html/index.html`. This excludes
macOS-only paths and the superuser tests.

On a Mac, `test-app-walk` replaces the hand-driven story walk: `swift/StoryWalk` drives
`Roger Roger Dev.app` through accessibility, one story file per `swift/StoryWalk/stories/*.json`,
each from fresh state and its own state, cache and runtime folders, and writes one evidence file
per step plus `summary.txt` to `/tmp/storywalk-evidence`. Walks that need the administrator
prompt (the network helper) run with `test-app-walk-superuser` and the password in
`STORYWALK_ADMIN_PASSWORD`. On a guest without a shared folder, run
`sh swift/StoryWalk/run.sh --tar > evidence.tar` (add `--superuser` for those walks).
`lint` checks the story files. The terminal needs Accessibility permission.
`test-app-walk-real` (`mise exec -- cmake --build --preset dev --target test-app-walk-real`) walks only
the steps marked `"requires": "real"` (Starting…, addresses, SIGINT wait, stale Kill, toolbar drag)
against the real hypervisor, not the fake guest: it needs libkrun, the installed network helper and
registry access, checks them first, and prints a PASS/FAIL line per step.

On a Mac, run `verify-package` (from the `stable` preset) for the packaged
binaries in both channels and layouts, with machine flows under
`CLANKERD_INTERNAL_HYPERVISOR_GUESTD` only in dev, and `verify-ffi-smoke` for the
`clankerd-ffi` Swift package. For real Hypervisor.framework boots, build the signed bundle and run `test-native` for bind semantics,
`verify-host-lifecycle` for lifecycle assertions, or `verify-host-networking`
for the one-command networking check (starts and stops, subnet choice,
address timing, traffic and isolation of `--network none`) through CMake. The
networking check needs the network helper
installed from the same bundle (administrator authorization) and registry
access; on Linux its target fails with a reason instead of running. See the
[verification skill](.agents/skills/verify-clankerd/SKILL.md) for prerequisites and evidence.

## Test MCP on a Mac

With the network helper running on the Mac, exercise the bundled MCP server
with a fresh state directory, a real VM, an exec job and machine cleanup.

```sh
mise exec -- cmake --build --preset stable --target verify-host-mcp
```

For host-only networking, use the `verify-host-mcp-host-only` target if
`192.168.231.0/24` is free. To select a different subnet, configure the
preset with `-DCLANKERD_MCP_HOST_ONLY_SUBNET=<unused-CIDR>`.

The smoke test pulls `debian:trixie` by default. To use a different image,
run the script directly with `--image` and the reference of an
ARM64 image containing `/bin/sh` and `/bin/sleep`.

```sh
python3 cmake/scripts/smoke-mcp.py build/artifact-stable/darwin-arm64/clankerd-mcp --image debian:trixie
```

For workloads that need Docker or Compose, see
[the DinD image instructions](images/dind/README.md).
