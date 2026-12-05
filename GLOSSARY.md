# Clankerd

Clankerd manages machines, their connectivity, and their storage.

## Language

### Machines

**Machine**:
A virtual machine managed by clankerd that runs a workload.
_Avoid_: Container when referring to the machine itself.

**Host**:
The Mac on which machines run.
_Avoid_: Server when referring to the host's role in machine networking.

**Guest**:
The operating system and software running inside a machine.

### Networking

**Virtual network**:
A group of machines attached to the same virtual network subnet.
_Avoid_: Group or domain as the name of the network object; subnet when referring to membership.

**Network membership**:
The relationship between a machine and the virtual network it joins.
_Avoid_: Peer participation or peer opt-out for this model.

**Peer**:
Another machine on the same virtual network.

**Subnet**:
An IP address range assigned to a network, expressed using an address and prefix length. A subnet describes addressing, not an isolation guarantee.
_Avoid_: IP address class when describing the network's address range.

**Singleton network**:
A virtual network containing exactly one machine.

**Shared network**:
A virtual network that supplies built-in Internet access in addition to connectivity with the host and peers.
_Avoid_: Shared as a synonym for unrestricted communication between virtual networks.

**Host-only network**:
A virtual network that provides connectivity with the host without supplying built-in Internet access.
_Avoid_: Offline, which suggests that host connectivity is also absent.

**Bridged attachment**:
A machine's connection to the physical LAN through an explicitly selected host interface, subject to that LAN's connectivity policy.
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

**Workload environment**:
The image-derived filesystem and execution context inside a **machine** where the developer runs tools and services.

### Storage

**Base disk**:
The disk built from an OCI image and cached as the source for **root disks**.
_Avoid_: Base root disk, cached root disk.

**Root disk**:
A **machine**’s boot disk, cloned from a **base disk**. It holds the **workload environment**.

**Volume**:
Named persistent storage that can be mounted in a **machine**.

**Volume disk**:
The disk that holds a **volume**’s data.
