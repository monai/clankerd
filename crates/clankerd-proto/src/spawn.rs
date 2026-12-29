//! The configuration file libclankerd hands to `clankerd-vmspawn`
//! (`clankerd-vmspawn --spec FILE`), plus the boot-directory conventions
//! shared by both sides.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Permission semantics for a host directory shared over virtio-fs.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum BindSemantics {
    /// Present the requesting guest's ownership; chmod changes host permissions.
    #[default]
    Simplified,
    /// Preserve guest ownership and permissions in host extended attributes.
    Complete,
}

/// vsock port clankerd-guestd listens on for `io.clankerd.Guest`.
pub const GUEST_VSOCK_PORT: u32 = 1024;
/// vsock port on the host that guestd dials for tunnels (the library's
/// host-side tunnel server).
pub const HOST_VSOCK_PORT: u32 = 1025;

/// Files in the boot directory (the guest's root over virtio-fs).
pub const BOOT_GUESTD: &str = "usr/sbin/clankerd-guestd";
pub const BOOT_WORKLOAD: &str = "etc/clankerd/workload.json";

/// Where the root disk shows up in the guest: the first virtio-blk device.
pub const ROOT_DEVICE: &str = "/dev/vda";
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnSpec {
    /// Host directory served as the guest root; holds guestd and its workload.
    pub boot_dir: PathBuf,
    /// Receives kernel, init and guestd console output.
    pub console_log: PathBuf,
    /// Written with the workload's exit code once guestd reports it.
    pub exit_file: PathBuf,
    /// Unix socket that reaches guestd's vsock port. The helper makes it
    /// available (libkrun creates it); the helper's own listener, inherited
    /// via `LISTEN_FDS`, proxies to it.
    pub vsock_socket: PathBuf,
    /// Unix socket where the library's tunnel server listens; guest
    /// connections to [`HOST_VSOCK_PORT`] are forwarded there.
    pub host_socket: PathBuf,
    pub cpus: u8,
    pub memory_mib: u32,
    /// Base disk during population or root disk during machine boot.
    /// Attached as the guest's first block device ([`ROOT_DEVICE`]).
    #[serde(default)]
    pub boot_disk: Option<PathBuf>,
    /// Population boot: guestd runs without a workload and serves only the
    /// root-disk methods, then powers off.
    #[serde(default)]
    pub populate: bool,
    /// Raw ext4 volumes in attachment order, following the optional root disk.
    #[serde(default)]
    pub volume_disks: Vec<PathBuf>,
    /// Host directories shared into the guest over virtio-fs.
    #[serde(default)]
    pub shares: Vec<Share>,
    /// virtio-net device backed by a unixgram socket.
    #[serde(default)]
    pub network_device: Option<NetworkDeviceSpec>,
    /// Forwarding owned by the helper; absent for population boots.
    #[serde(default)]
    pub forwarding: Option<ForwardingConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
/// Host-only forwarding configuration, shared with the VM helper.
pub struct ForwardingConfig {
    pub control_socket: PathBuf,
    pub socket_bindings: Vec<crate::tunnel::SocketBinding>,
}

/// A host directory shared over virtio-fs; the guest mounts it by `tag`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub tag: String,
    pub path: PathBuf,
    #[serde(default)]
    pub semantics: BindSemantics,
    #[serde(default)]
    pub read_only: bool,
}

/// One virtio-net device attached through the native network helper.
/// The VM process sends these as one attach request; the helper turns
/// them into macOS settings. `state_dir` lets the attach save the
/// subnets the helper reports, in the network record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkDeviceSpec {
    pub network_id: String,
    pub mode: clankerd_network_ipc::NetworkAttachmentMode,
    pub bridge_interface: Option<String>,
    pub machine_id: String,
    pub ipv4: Option<clankerd_network_ipc::SubnetSpec>,
    pub ipv6: Option<clankerd_network_ipc::SubnetSpec>,
    pub state_dir: PathBuf,
    pub mac: [u8; 6],
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::path::PathBuf;

    #[test]
    fn shares_preserve_explicit_fields_and_apply_omitted_defaults() {
        let value = json!({"tag":"data", "path":"/data"});
        let share: Share = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            share,
            Share {
                tag: "data".into(),
                path: "/data".into(),
                semantics: BindSemantics::Simplified,
                read_only: false,
            }
        );
        for semantics in [BindSemantics::Simplified, BindSemantics::Complete] {
            for read_only in [false, true] {
                let mut value = value.clone();
                value["semantics"] = json!(semantics);
                value["read_only"] = json!(read_only);
                let decoded: Share = serde_json::from_value(value).unwrap();
                assert_eq!(decoded.semantics, semantics);
                assert_eq!(decoded.read_only, read_only);
            }
        }
    }

    #[test]
    fn volume_disks_decode_as_an_ordered_collection_that_may_be_absent() {
        for (disks, expected) in [
            (Value::Null, vec![]),
            (
                json!(["/example/first.ext4", "/example/second.ext4"]),
                vec!["/example/first.ext4", "/example/second.ext4"],
            ),
        ] {
            let mut input = json!({
                "boot_dir": "/example/boot", "console_log": "/example/console",
                "exit_file": "/example/exit", "vsock_socket": "/example/guest.sock",
                "host_socket": "/example/host.sock", "cpus": 1, "memory_mib": 128,
            });
            if !disks.is_null() {
                input["volume_disks"] = disks;
            }
            let spec: SpawnSpec = serde_json::from_value(input).unwrap();
            let expected: Vec<PathBuf> = expected.into_iter().map(PathBuf::from).collect();
            assert_eq!(spec.volume_disks, expected);
        }
    }
}
