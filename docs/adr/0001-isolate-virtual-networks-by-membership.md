---
status: retired
---

# Isolate virtual networks by membership

This record describes the former PF enforcement design. Clankerd now delegates
cross-network reachability to macOS routing and firewall policy.

The former design used distinct subnets and host PF rules to allow communication
within each virtual network and block routed traffic between networks. A network
with one member provided individual isolation. On macOS 15, mixed native
isolation on one subnet failed, and packet captures showed that routed traffic
could cross subnets. Controlled PF tests blocked that traffic while preserving
the tested host and Internet paths.
