//! The `Vmm` extension point: whatever boots a machine and runs guestd in it.
//!
//! [`VmspawnVmm`] (the clankerd-vmspawn helper, running libkrun) is the
//! production implementation; [`InternalLocalProcessVmm`] runs guestd as a local process and is the stand-in used
//! by seam A tests and development.

#[cfg(not(clankerd_stable))]
mod internal_fake;
mod process;
mod vmspawn;

#[cfg(not(clankerd_stable))]
pub use internal_fake::InternalFakeVmm;
pub use process::InternalLocalProcessVmm;
pub use vmspawn::VmspawnVmm;
pub(crate) use vmspawn::{explain_exit, spawn_helper};

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use clankerd_proto::guest::Workload;
pub use clankerd_proto::spawn::Share;

use crate::error::Result;

#[derive(Debug, Clone, Default)]
pub struct VolumeLocks(Arc<[File]>);

impl VolumeLocks {
    pub(crate) fn new(files: Vec<File>) -> Self {
        Self(files.into())
    }

    pub fn files(&self) -> &[File] {
        &self.0
    }
}

/// Everything a VMM needs to boot one machine.
#[derive(Debug, Clone)]
pub struct BootSpec {
    /// Host forwarding configuration, used by helpers that own its listeners.
    pub forwarding: clankerd_proto::spawn::ForwardingConfig,
    pub machine_id: String,
    pub machine_dir: PathBuf,
    /// Unix socket path the VMM must make reachable as the guest's varlink
    /// endpoint (stands in for vsock).
    pub guest_socket: PathBuf,
    /// Unix socket path the VMM must make reachable to the guest as the host's
    /// tunnel endpoint (stands in for a vsock port the guest dials).
    pub host_socket: PathBuf,
    /// File the VMM must create with the workload's exit code once it ended,
    /// so the result survives the death of the library process.
    pub exit_file: PathBuf,
    pub workload: Workload,
    /// The machine's ext4 root disk, when it was built from an image. A VMM
    /// that boots a real VM attaches it as the first block device and has
    /// guestd pivot into it; the local stand-in ignores it.
    pub root_disk: Option<PathBuf>,
    pub cpus: Option<u32>,
    pub memory: Option<u64>,
    /// The machine's volume disks (sparse raw ext4), in mount order after
    /// the optional root disk. guestd formats, grows and mounts them per
    /// `workload.mounts`; the local stand-in ignores it.
    pub volume_disks: Vec<PathBuf>,
    /// Host directories to share over virtio-fs, mounted by tag per
    /// `workload.mounts`; the local stand-in ignores them.
    pub shares: Vec<Share>,
    /// The machine's native network attachment. The VM runner acquires its
    /// packet descriptor from the helper before booting libkrun.
    pub network_device: Option<clankerd_proto::spawn::NetworkDeviceSpec>,
}

/// A booted machine. The VMM process must outlive the library process.
#[derive(Debug, Clone, Copy)]
pub struct BootHandle {
    /// Process to signal to force the machine down.
    pub pid: u32,
}

pub trait Vmm: Send + Sync {
    /// Connect through the helper's control socket instead of serving forwarding in the caller.
    fn owns_forwarding(&self) -> bool {
        false
    }
    fn initializes_volume_attachments(&self) -> bool {
        false
    }

    /// Starts the machine without waiting for guest readiness. Backends that
    /// attach writable volume disks retain the reservations until the VM exits.
    fn boot(&self, spec: &BootSpec, locks: &VolumeLocks) -> Result<BootHandle>;

    /// Whether the recorded VMM process is still alive, independently of its
    /// guest management transport. Reattaching must not destroy a live machine
    /// merely because vsock is temporarily unavailable.
    fn is_alive(&self, handle: &BootHandle) -> bool {
        if handle.pid == 0 {
            return false;
        }
        (unsafe { libc::kill(handle.pid as i32, 0) == 0 })
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }

    /// Polled while waiting for the guest to become ready: fail fast, with the
    /// reason, if the VMM is known to have died. Implementations without a
    /// way to tell keep the default and rely on the start timeout.
    fn check_alive(&self, _spec: &BootSpec, _handle: &BootHandle) -> Result<()> {
        Ok(())
    }
}

/// Used when no VMM is configured: every boot fails with a clear error.
#[derive(Debug, Default)]
pub struct UnavailableVmm;

impl Vmm for UnavailableVmm {
    fn boot(&self, _spec: &BootSpec, _locks: &VolumeLocks) -> Result<BootHandle> {
        Err(crate::Error::unavailable(
            "no VMM backend configured (vmctl selects libkrun on macOS only)",
        ))
    }
}
