//! Standards-based automatic networking, supervised independently of the workload.
//!
//! Boot brings the interface up and starts dhcpcd in the background, then
//! returns: addresses may arrive later, and a dead network does not stop
//! the workload. A crashed dhcpcd is not restarted; `status` reports it
//! until the machine is stopped and started.

pub mod files;
pub mod hook;
mod iface;
mod snapshot;

use clankerd_proto::guest::{NetworkAttachmentMode, NetworkConfig, NetworkFamilies, NetworkStatus};
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// The only interface guestd configures. The VM always attaches its
/// virtio-net device as `eth0`, so the name stays in the guest instead
/// of travelling in `NetworkConfig`.
const INTERFACE: &str = "eth0";

/// The families of the network this guest booted with, remembered so
/// `status` can report only the families the network has. Unset (no
/// network setup yet) means both, matching `NetworkStatus::default`.
static FAMILIES: std::sync::OnceLock<NetworkFamilies> = std::sync::OnceLock::new();

static CLIENT_RUNNING: AtomicBool = AtomicBool::new(false);
/// dhcpcd's pid, or 0 when it is not running. Its process group is the
/// group to signal on shutdown so the lease is released cleanly.
static CLIENT_PID: AtomicU32 = AtomicU32::new(0);

pub fn prepare() {
    for error in files::write_sysctls(Path::new("/proc/sys"), &files::FORWARDING_SYSCTLS) {
        eprintln!("clankerd-guestd: {error}");
    }
    if let Err(error) = iface::set_up("lo") {
        eprintln!("clankerd-guestd: bringing lo up: {error}");
    }
}

pub fn setup(config: &NetworkConfig) -> Result<(), String> {
    let _ = FAMILIES.set(config.families);
    iface::wait_for(INTERFACE, Duration::from_secs(10)).map_err(|error| error.to_string())?;
    iface::set_up(INTERFACE).map_err(|error| error.to_string())?;
    // IPv4-only: turn IPv6 off on this interface only, so `::1` on `lo`
    // keeps working. dhcpcd's `--ipv4only` does the same for the client;
    // the sysctl stops the kernel offering IPv6 on the interface at all.
    // The global forwarding sysctls in `prepare` are untouched.
    for error in files::write_sysctls(Path::new("/proc/sys"), &family_sysctls(config)) {
        eprintln!("clankerd-guestd: {error}");
    }
    fs::create_dir_all("/run/clankerd/dhcpcd").map_err(|error| error.to_string())?;
    fs::create_dir_all("/run/clankerd/network").map_err(|error| error.to_string())?;
    hook::refresh().map_err(|error| format!("initializing resolver: {error}"))?;
    let mut command = Command::new("/sbin/dhcpcd");
    command
        .args([
            "-B",
            "-f",
            "/etc/clankerd/dhcpcd.conf",
            "-c",
            "/usr/lib/clankerd/network-hook",
        ])
        .args(dhcpcd_flags(config))
        .arg(INTERFACE)
        .process_group(0)
        .env_clear()
        .env("PATH", "/sbin:/bin:/usr/sbin:/usr/bin")
        .stdin(Stdio::null());
    let mut child = crate::power::spawn_owned(&mut command)
        .map_err(|error| format!("starting bundled dhcpcd: {error}"))?;
    CLIENT_PID.store(child.id(), Ordering::Relaxed);
    CLIENT_RUNNING.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        let pid = child.id();
        let result = child.wait();
        CLIENT_PID.store(0, Ordering::Relaxed);
        CLIENT_RUNNING.store(false, Ordering::Relaxed);
        crate::power::release(pid);
        if let Err(error) = hook::clear() {
            eprintln!("clankerd-guestd: clearing client evidence: {error}");
        }
        eprintln!("clankerd-guestd: automatic network configuration client stopped: {result:?}");
    });
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if let Err(error) = hook::refresh() {
                eprintln!("clankerd-guestd: updating resolver: {error}");
            }
        }
    });
    Ok(())
}

/// Per-interface sysctls for the families. Only IPv4-only needs one:
/// disable IPv6 on `eth0` alone (`net.ipv6.conf.eth0.disable_ipv6`).
fn family_sysctls(config: &NetworkConfig) -> Vec<(&'static str, &'static str)> {
    match config.families {
        NetworkFamilies::Ipv4Only => {
            vec![("net.ipv6.conf.eth0.disable_ipv6", "1")]
        }
        NetworkFamilies::Ipv6Only | NetworkFamilies::Both => Vec::new(),
    }
}

/// dhcpcd 10.5.2 flags for the mode and families (verified against the
/// `v10.5.2` source, `src/if-options.c` long-options table and
/// `dhcpcd.conf.5.in`): the shared/host-only helper assigns every IPv4
/// address, so the ARP conflict check (`--noarp`) is off there and stays
/// on for bridged LANs; `--ipv4only`/`--ipv6only` are the
/// `noipv6`/`noipv4` equivalents, which switch only the interface's
/// protocols and leave `::1` alone. First-request delay and retry
/// interval live in `dhcpcd.conf` (`nodelay`, `initial_interval 1`).
fn dhcpcd_flags(config: &NetworkConfig) -> Vec<&'static str> {
    let mut flags = Vec::new();
    if !matches!(config.mode, NetworkAttachmentMode::Bridged) {
        flags.push("--noarp");
    }
    match config.families {
        NetworkFamilies::Ipv4Only => flags.push("--ipv4only"),
        NetworkFamilies::Ipv6Only => flags.push("--ipv6only"),
        NetworkFamilies::Both => {}
    }
    flags
}

/// Signals dhcpcd's process group so a clean shutdown releases the lease
/// (`release` in `dhcpcd.conf`); a killed or crashed machine sends no
/// signal and releases nothing. Waits briefly for the client to exit,
/// then leaves the rest of teardown to `power`.
pub fn shutdown() {
    let pid = CLIENT_PID.load(Ordering::Relaxed);
    if pid == 0 {
        return;
    }
    unsafe {
        libc::kill(-(pid as i32), libc::SIGTERM);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while CLIENT_RUNNING.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    if CLIENT_RUNNING.load(Ordering::Relaxed) {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

pub fn status() -> NetworkStatus {
    snapshot::read(
        INTERFACE,
        FAMILIES.get().copied().unwrap_or(NetworkFamilies::Both),
    )
}

fn client_running() -> bool {
    CLIENT_RUNNING.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(mode: NetworkAttachmentMode, families: NetworkFamilies) -> NetworkConfig {
        NetworkConfig { mode, families }
    }

    #[test]
    fn conflict_check_is_off_unless_bridged_and_only_the_present_family_runs() {
        assert_eq!(
            dhcpcd_flags(&config(
                NetworkAttachmentMode::Shared,
                NetworkFamilies::Both
            )),
            ["--noarp"]
        );
        assert_eq!(
            dhcpcd_flags(&config(
                NetworkAttachmentMode::HostOnly,
                NetworkFamilies::Ipv4Only
            )),
            ["--noarp", "--ipv4only"]
        );
        assert_eq!(
            dhcpcd_flags(&config(
                NetworkAttachmentMode::Bridged,
                NetworkFamilies::Both
            )),
            Vec::<&str>::new()
        );
        assert_eq!(
            dhcpcd_flags(&config(
                NetworkAttachmentMode::Bridged,
                NetworkFamilies::Ipv6Only
            )),
            ["--ipv6only"]
        );
    }

    #[test]
    fn ipv4_only_disables_ipv6_on_the_interface_only() {
        assert_eq!(
            family_sysctls(&config(
                NetworkAttachmentMode::Shared,
                NetworkFamilies::Ipv4Only
            )),
            vec![("net.ipv6.conf.eth0.disable_ipv6", "1")]
        );
        for families in [NetworkFamilies::Ipv6Only, NetworkFamilies::Both] {
            assert!(family_sysctls(&config(NetworkAttachmentMode::Shared, families)).is_empty());
        }
    }
}
