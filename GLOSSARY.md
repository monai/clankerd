# clankerd

clankerd manages machines, their connectivity, and their storage.

## Naming convention

- Use one glossary term for each domain concept across the codebase. Define new concepts here when you introduce them.
- Keep the term's words in order. Change case and separators to match the identifier. Use abbreviations only when they are part of the glossary term.
- Add words that distinguish what the value represents or how callers use it. Omit a qualifier from a member name when its owner supplies the same meaning.
- Keep third-party spellings where the third party requires them. Use glossary terms elsewhere.
- When changing a clankerd name, update its definition and all uses together. Leave no alias for the previous name.

Write *moon lantern* as `MoonLantern`, `moon_lantern`, or `moon-lantern`. Use `MoonLanternSpec` for creation inputs and `MoonLanternHandle` for access to an opened lantern. Use `MoonLanternGlowMode` for the type and `glow_mode` for the field on `MoonLantern`.

## Language

### Product

**clankerd**:
The name of this product. Write it in lowercase everywhere, also at the start of a sentence and in headings. Change its case only where an identifier requires it, as in `CLANKERD_STATE_DIR`.
_Avoid_: Clankerd

**Channel**:
A build-time identity, `stable` or `dev` (dev by default), that decides program names, helper label, Mach service and log, state/cache/runtime directory names, automatic IPv4 pool and signing identifiers. Stable and dev share nothing, so both can be installed and used at once.
_Avoid_: Flavor, edition, or build type when the channel identities are meant.

### Resources and operations

**Resource**:
A machine, OCI image, virtual network or volume managed by clankerd.

**Resource identifier (ID)**:
The canonical identity of a resource. Use the full generated ID for a machine or virtual network, the image digest for an OCI image and the volume name for a volume. The abbreviation ID is permitted.

**Resource name**:
A human-readable name assigned to a resource. A name can be reused after removal.

**Resource reference**:
An input that resolves to an existing resource. Depending on the resource, this can be a name, full ID, unique ID prefix or OCI image reference.

**Operation**:
An attempt to change one resource. A batch produces one operation per target.

**Operation target**:
The resource reference supplied by the caller or the name requested at creation. An unnamed creation has no target.

### Machines

**Machine**:
A virtual machine managed by clankerd that runs a workload.
_Avoid_: Container when referring to the machine itself.

**Host**:
The Mac on which machines run.
_Avoid_: Server when referring to the host's role in machine networking.

**Guest**:
The operating system and software running inside a machine.

**Internal hypervisor guestd**:
An internal, unsupported option in dev builds: `CLANKERD_INTERNAL_HYPERVISOR_GUESTD=<path to a guest daemon program>` makes `clankerd-vmspawn` run that program as a local host process instead of booting a machine, with the root disk as a plain directory. The program is the real `clankerd-guestd` on Linux and `clankerd-internal-fake-guestd` on macOS, which runs workloads and exec as host processes and supports only run, exec, logs, events, stop and remove. Stable builds do not read the variable and contain no fake binaries. Hidden from `--help`, `--describe-contract` and MCP tools.
_Avoid_: Fake VM, mock hypervisor, or a supported backend.

### Networking

**IP family**:
IPv4 or IPv6. Every network has both, and neither is preferred.

**Virtual network**:
A named network with a mode and both IP families. Shared and host-only networks have subnets; bridged networks have a bridge interface instead of subnets. It can exist before any machine joins.
_Avoid_: Group or domain as the name of the network object; subnet when referring to membership.

**Virtual network mode**:
The mode of a virtual network. It is shared, host-only, or bridged.

**Network membership**:
The relationship between a machine and the virtual network it joins. A machine has at most one network; it may have none.
_Avoid_: Peer participation or peer opt-out for this model.

**Peer**:
Another machine on the same virtual network.

**Subnet**:
An IP address range assigned to a network, expressed using an address and prefix length. A subnet describes addressing, not an isolation guarantee.
_Avoid_: IP address class when describing the network's address range.

**Default network**:
The virtual network named `default`. A machine that names no network joins it; clankerd creates it, shared, when a machine first needs it. It is an ordinary virtual network, stored by ID like any other.

**Shared network**:
A virtual network that supplies built-in Internet access in addition to connectivity with the host and peers.
_Avoid_: Shared as a synonym for unrestricted communication between virtual networks.

**Host-only network**:
A virtual network that provides connectivity with the host without supplying built-in Internet access.
_Avoid_: Offline, which suggests that host connectivity is also absent.

**Bridged network**:
A virtual network that connects its machines to the physical LAN through an explicitly selected host interface, subject to that LAN's connectivity policy.
_Avoid_: Shared network when referring to a physical LAN attachment.

**Gateway**:
The network endpoint through which a guest sends traffic destined beyond its local subnet.
_Avoid_: Physical router when the endpoint belongs to the host's virtual networking.

### Guest management

**Guest management environment**:
The privileged filesystem and execution context inside a machine, independent of the workload's files and configuration.

**Guest control plane**:
The management software running inside the guest management environment.

**Guest control plane dependencies**:
The third-party binaries, libraries and supporting files required by the guest control plane.

### Workload

**Workload**:
The main process inside a machine. The machine can remain running after the workload exits.

**Workload environment**:
The image-derived filesystem and execution context inside a **machine** where the developer runs tools and services.

### Storage

**OCI image**:
The source of a machine's initial filesystem and workload configuration.

**Base disk**:
The disk built from an OCI image and cached as the source for **root disks**.
_Avoid_: Base root disk, cached root disk.

**Root disk**:
A **machine**’s boot disk, cloned from a **base disk**. It holds the **workload environment**.

**Volume**:
Named persistent storage that can be mounted in a **machine**.

**Volume disk**:
The disk that holds a **volume**’s data.

**Volume contents**:
The `contents/` directory on a **volume disk**, mounted into the **workload environment**.

### Tests

**End-to-end test**:
A test that starts a built program (`vmctl`, `clankerd-vmspawn`, `clankerd-guestd`, …), uses an image or needs the network.

**Code test**:
Any other test. It calls functions in the test process only.

**Superuser test**:
A code or end-to-end test that needs superuser access. A code test sits in `mod tests::superuser`, an end-to-end test in `crates/clankerd-tests/tests/<crate>/superuser/`. Every other test is an **ordinary test**. A test is in exactly one group.
