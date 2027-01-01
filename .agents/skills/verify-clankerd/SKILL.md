---
name: verify-clankerd
description: Selects, runs and reports verification for changes to the clankerd engine, `vmctl`, MCP, packaging or the Roger Roger app. Use after such a change, before handing work over.
---

# Verify clankerd

**Container**: this Linux container. It runs code tests and lint.

**Test VM**: the macOS VM `clankerd-test`, driven with `vmpal_*` tools. It has no nested virtualization, so machines run on the **fake hypervisor**.

**Fake hypervisor**: a dev build with `CLANKERD_INTERNAL_HYPERVISOR_GUESTD` set runs workloads as host processes instead of booting a guest. It proves command flows, not boots, networking or signing.

**Host Mac**: the user's Apple Silicon Mac with the real hypervisor. You cannot reach it.

**Proven**: a command ran at a site that can exercise the promise, and you read its output.

## Steps

1. List the promises the change affects. Pick targets from [the target table](references/execution.md#targets). Done when each promise has a target and a site.
2. Run the container targets as [AGENTS.md](../../../AGENTS.md#tests) says. Done when each exited 0.
3. Run each target that fits the test VM there, following [the test VM notes](references/execution.md#test-vm). Done when each exited 0 and you read its evidence.
4. For each promise only the host Mac can prove, hand over the commands and prerequisites. Request whole targets. Done when the request names the revision, the dirty patch and the prerequisites.
5. Done when every promise is proven or listed as unverified with the reason.

## Output format

```text
Change: <promise affected>
Proven: <target, site, result, evidence path>
Host request: <revision and dirty patch, targets, prerequisites, return path>
Unverified: <promise and why>
```

Example.

```text
Change: Bind mounts keep guest ownership across restart.
Proven: check, test-code, test-build in the container, exit 0. test-app-walk in the test VM, all stories pass, /tmp/storywalk-evidence.
Host request: Revision 8cfb7e6 plus the working-tree patch. Run `mise exec -- cmake --build --preset default --target test-native` on an Apple Silicon Mac. Return the output and exit status.
Unverified: Named-volume persistence. No target covers it.
```

## Rules

- A target that fails with a "requires Apple Silicon macOS" or "requires Linux" message proves nothing.
- A pass on the fake hypervisor does not prove a real boot.
- Run only targets that exist in `cmake/*.cmake`. Report a promise with no target as unverified.
- Do not run Docker in the container to imitate clankerd.
- Remove only what the run created. Keep evidence outside state directories.
- Identify a build by revision and dirty patch, not by version.
