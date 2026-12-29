---
name: verify-clankerd
description: Selects and runs clankerd CLI and library verification in Linux, and prepares stable native VM test handoffs for a macOS operator.
---

# Verify clankerd

**Local checks** run in the Linux development container. **Host journeys** exercise actual Linux VMs on Apple Silicon macOS. This skill is a draft. Native journeys remain unproved until an operator executes them against the matching signed bundle.

## Steps

1. Read [the surface map](references/surface.md). Select groups from the public promises affected by the change. Use historical scripts to discover affected surfaces, then derive assertions from docs, public types and callers.
2. Run local checks first. Read [execution and evidence](references/execution.md) for commands, prerequisites and limitations.
3. For native changes, prepare a handoff for the macOS operator. Keep the coding agent in Linux. Request one or more stable groups even when they cover more than the changed behavior. Keep long recovery, workload and distribution checks separate from ordinary VM journeys.
4. Inspect returned command output, exit statuses and resulting state. Record failures and missing prerequisites separately. A skipped or scaffold-only journey supplies no native proof.
5. Clean up only resources created by the run. Retain evidence independently of scratch state.

## Output format

```text
Change: <public promise affected>
Local evidence: <commands, results, artifact paths>
Host request: <revision and dirty patch identity; artifact build; selected groups>
Prerequisites: <operator environment and fixtures>
Commands: <short stable commands from the checked-in verification interface>
Return: <evidence directory and summary>
Unverified: <remaining promises and why>
```

Example for a bind-permission change.

```text
Change: Complete bind semantics preserve guest ownership across restart.
Local evidence: Workspace tests and lint passed. Native permissions remain unverified.
Host request: Use the same revision and patch as this checkout. Build the signed bundle and run the existing bind-semantics subset.
Prerequisites: Apple Silicon macOS, native build dependencies, writable temporary Mac directory.
Commands: mise exec -- cmake --build --preset default --target test-native
Return: Build output, test output and exit status.
Unverified: The existing native target covers bind semantics only. Named-volume persistence remains unverified. The broader storage group is not implemented.
```

Use exact revision identifiers and actual results in a real handoff. Read the checked-in verification scaffold before requesting its group commands. Do not invent a command for a planned group.

## Packaging check and internal hypervisor guestd

`verify-package` is the one command that proves the packaged binaries. From
the `stable` preset it builds both channels' `release` and `bundle-payload`
outputs and checks both layouts of both channels: version/channel, the
machine flows under `CLANKERD_INTERNAL_HYPERVISOR_GUESTD` for dev (with exec with
and without a terminal, volumes, networks and images), real boots failing with a
`Hypervisor.framework` error, side-by-side state and helpers, helper
install/status/reinstall/uninstall, archive and bundle contents and
signatures, checksums, a bad signing identity, notarization without
credentials, no Homebrew paths, and symlinked CLIs:

```sh
mise exec -- cmake --build --preset stable --target verify-package
```

Run it as a non-root user with passwordless sudo (it uses `sudo -n` for the
root steps) and with registry access for `alpine:3.20`. It refuses to start
while either channel's helper is installed or `/usr/local/bin/vmctl` or
`vmctl-dev` exists. On success it prints
only `verify-package: OK`; on failure one `FAIL <check>: expected …, got …`
line per failed check. It uses temporary state/cache/runtime directories
and removes only what it created.
Run it twice when checking idempotence: the second run must leave no extra
`/tmp` files and no machines, networks or volumes in either channel's
default state. The `dev` and `stable` presets do not require Homebrew.

Machine flows on a Mac without nested virtualization (for example the
packaging VM, where real boots fail with a `Hypervisor.framework` error) are
proved in dev builds with `CLANKERD_INTERNAL_HYPERVISOR_GUESTD=<path>`:
`clankerd-vmspawn` runs that guest daemon program instead of booting a machine,
and the root disk is a plain directory. On macOS the program is
`clankerd-internal-fake-guestd`, which runs workloads and exec as local host
processes, attaches no network and reports no IP address. On Linux it is the real
`clankerd-guestd`. The variable is internal and unsupported: hidden from
`--help`, `--describe-contract` and MCP tools, and ignored by stable builds.
`verify-package` passes the fake's path; `clankerd-ffi-smoke` does not use it.
Keep the real-hypervisor host journeys below (`verify-host-lifecycle`,
`verify-host-networking`, `verify-host-mcp`, `test-native`) for real Macs with
nested virtualization, where guest boots, network traffic and signing identities
are actually exercised. A pass under `CLANKERD_INTERNAL_HYPERVISOR_GUESTD` is not
proof of a real boot.

## Networking check

`verify-host-networking` is the one command for the networking journey. It builds the signed bundle and runs the ignored `networking_check_reports_address_timing_reuse_and_idle_silence` test in `crates/clankerd-tests/tests/vmctl/native_verification.rs`, using a fresh evidence/state directory and removing only the machines and networks it created:

```sh
mise exec -- cmake --build --preset default --target verify-host-networking
```

Prerequisites: Apple Silicon macOS, the network helper installed from the same bundle (`sudo <vmctl> helper install`, which requires administrator authorization), and registry access for `IMAGE` (default `ghcr.io/monai/clankers:slim`). On Linux the target fails with "Native verification requires Apple Silicon macOS"; it does not prove the journey.

The test prints `networking <check>:` lines, one per check or per round. [Execution and evidence](references/execution.md#networking) lists the checks, what each asserts, and what is only reported.
