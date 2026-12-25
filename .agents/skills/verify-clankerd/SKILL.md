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

## Networking check

`verify-host-networking` is the one command for the networking journey (ticket 07). It builds the signed bundle and runs the ignored `networking_check_reports_address_timing_reuse_and_idle_silence` test in `crates/vmctl/tests/native_verification.rs`, using a fresh evidence/state directory and removing only the machines and networks it created:

```sh
mise exec -- cmake --build --preset default --target verify-host-networking
```

Prerequisites: Apple Silicon macOS, the network helper installed from the same bundle (`install-network-helper`, which requires administrator authorization), and registry access for `IMAGE` (default `ghcr.io/monai/clankers:slim`). On Linux the target fails with "Native verification requires Apple Silicon macOS"; it does not prove the journey.

A passing run is quiet apart from one reported line per check: dead-network exec, shared IPv4/IPv6 timing with addresses, IPv4 reuse after a restart, idle silence, host-only IPv4 timing, restart keeping subnets, and two live networks avoiding the same routable IPv4 and IPv6 subnet. Host-only IPv6 stays link-local only, so it is a skip, not a failure. The shared IPv6 line reports the omitted-subnet case as `unknown`, because no inspect seam distinguishes macOS omitting the subnet from reporting it. See [execution and evidence](references/execution.md) for the exact fixtures and seams.
