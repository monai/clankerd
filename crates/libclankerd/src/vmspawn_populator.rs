//! The VM-backed [`BaseDiskPopulator`]: a *population boot* through the
//! `clankerd-vmspawn` helper.
//!
//! The helper boots a VM whose root is a throwaway boot directory holding
//! clankerd-guestd and the packaged e2fsprogs, with the blank disk attached as
//! the first block device. guestd runs with `--populate`, the library streams
//! it the merged tar over the usual guest socket (`PopulateDisk`), guestd
//! formats the disk, unpacks the tar on it and powers the VM off. Nothing
//! filesystem-level runs on the host.
//!
//! On Linux the same path runs with the helper's `--internal-hypervisor-guestd`: guestd is a
//! local process and a directory can stand in for the block device.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use clankerd_proto::spawn::{ROOT_DEVICE, SpawnSpec};

use crate::error::{Error, Result};
use crate::guest::{EventStream, Next};
use crate::guest_management_environment::{BOOT_REQUIRED, place};
use crate::rootdisk::{BaseDiskPopulator, populate_over};
use crate::vmm::explain_exit;

const SPEC_FILE: &str = "vmspawn.json";
const LOG_FILE: &str = "vmspawn.log";
const CONSOLE_FILE: &str = "console.log";
const BOOT_TIMEOUT: Duration = Duration::from_secs(120);
const POWER_OFF_TIMEOUT: Duration = Duration::from_secs(30);

/// Builds base disks with a VM booted by clankerd-vmspawn.
#[derive(Debug, Clone)]
pub struct VmspawnPopulator {
    vmspawn: PathBuf,
    guest_management_environment: PathBuf,
    internal_hypervisor_guestd: Option<PathBuf>,
}

impl VmspawnPopulator {
    /// Uses the host launcher and the packaged guest management environment.
    pub fn new(
        vmspawn: impl Into<PathBuf>,
        guest_management_environment: impl Into<PathBuf>,
    ) -> Self {
        VmspawnPopulator {
            vmspawn: vmspawn.into(),
            guest_management_environment: guest_management_environment.into(),
            internal_hypervisor_guestd: None,
        }
    }

    /// Internal: for clankerd's own tests. Not supported. The helper runs the guestd at `path` as a local
    /// process instead of booting a VM, and `base_disk` may be a directory.
    #[cfg(not(clankerd_stable))]
    pub fn internal_hypervisor_guestd(mut self, path: impl Into<PathBuf>) -> Self {
        self.internal_hypervisor_guestd = Some(path.into());
        self
    }

    fn prepare_boot_dir(&self, boot: &Path) -> Result<()> {
        let required = if self.internal_hypervisor_guestd.is_some() {
            &["sbin/mke2fs"]
        } else {
            BOOT_REQUIRED
        };
        place(&self.guest_management_environment, boot, required)
    }
}

impl BaseDiskPopulator for VmspawnPopulator {
    fn cached_disk_valid(&self, base_disk: &Path) -> Result<bool> {
        if self.internal_hypervisor_guestd.is_some() {
            return Ok(true);
        }
        if !fs::metadata(base_disk)?.is_file() {
            return Ok(false);
        }
        Ok(fs::metadata(base_disk)?.len() >= crate::rootdisk::ext4_capacity(base_disk)?)
    }

    fn populate(&self, base_disk: &Path, size: u64, tar: &mut dyn Read) -> Result<()> {
        let work = tempfile::Builder::new().prefix("clankerd-pop").tempdir()?;
        let boot = work.path().join("boot");
        self.prepare_boot_dir(&boot)?;

        let capacity = if fs::metadata(base_disk)?.is_file() {
            let len = fs::metadata(base_disk)?.len();
            File::options()
                .write(true)
                .open(base_disk)?
                .set_len(size.max(len))?;
            Some(size.max(len))
        } else {
            None
        };

        let socket = work.path().join("g.sock");
        let spec = SpawnSpec {
            forwarding: None,
            boot_dir: boot,
            console_log: work.path().join(CONSOLE_FILE),
            exit_file: work.path().join("exit"),
            vsock_socket: work.path().join("g.vsock"),
            host_socket: work.path().join("h.sock"),
            cpus: 2,
            memory_mib: 1024,
            boot_disk: Some(base_disk.to_path_buf()),
            populate: true,
            volume_disks: Vec::new(),
            shares: Vec::new(),
            network_device: None,
        };
        let spec_file = work.path().join(SPEC_FILE);
        fs::write(&spec_file, serde_json::to_vec_pretty(&spec)?)?;

        let listener = UnixListener::bind(&socket)
            .map_err(|e| Error::system(format!("binding {}: {e}", socket.display())))?;
        let log = work.path().join(LOG_FILE);
        let mut child = crate::vmm::spawn_helper(
            &self.vmspawn,
            &spec_file,
            &log,
            &listener,
            self.internal_hypervisor_guestd.as_deref(),
            &crate::vmm::VolumeLocks::default(),
        )?;
        drop(listener);

        let result: Result<()> = (|| {
            wait_ready(&socket, &mut child, &log)?;
            let device = if self.internal_hypervisor_guestd.is_some() {
                base_disk.to_path_buf()
            } else {
                PathBuf::from(ROOT_DEVICE)
            };
            populate_over(&socket, &device, size, tar)?;
            wait_for_power_off(&mut child)?;
            if let Some(capacity) = capacity
                && base_disk.is_file()
            {
                File::options()
                    .write(true)
                    .open(base_disk)?
                    .set_len(capacity)?;
            }
            Ok(())
        })();
        if let Err(e) = &result {
            kill(&mut child);
            let console = fs::read_to_string(work.path().join(CONSOLE_FILE)).unwrap_or_default();
            let tail: Vec<&str> = console.lines().rev().take(5).collect();
            let preserved = work.keep();
            if !tail.is_empty() && !e.message().contains("clankerd-vmspawn exited") {
                let tail: Vec<&str> = tail.into_iter().rev().collect();
                return Err(Error::new(
                    e.kind(),
                    format!(
                        "population boot: {} (guest console: {}; diagnostics: {})",
                        e.message(),
                        tail.join(" | "),
                        preserved.display()
                    ),
                ));
            }
            return Err(Error::new(
                e.kind(),
                format!(
                    "population boot: {} (diagnostics: {})",
                    e.message(),
                    preserved.display()
                ),
            ));
        }
        result
    }
}

/// Waits until guestd answers on the guest socket, failing fast with the
/// helper's own explanation if it dies first.
fn wait_ready(socket: &Path, child: &mut Child, log: &Path) -> Result<()> {
    let deadline = Instant::now() + BOOT_TIMEOUT;
    loop {
        if let Ok(mut stream) = EventStream::connect(socket)
            && matches!(
                stream.next(Some(
                    deadline.min(Instant::now() + Duration::from_millis(500))
                ))?,
                Next::Event(clankerd_proto::guest::Event::Ready)
            )
        {
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            let error = explain_exit(&fs::read_to_string(log).unwrap_or_default());
            return Err(Error::new(
                error.kind(),
                format!("{} (helper {status})", error.message()),
            ));
        }
        if Instant::now() >= deadline {
            return Err(Error::unavailable(format!(
                "timed out after {BOOT_TIMEOUT:?} waiting for the population boot"
            )));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// After the reply the guest powers off and the helper exits with it.
fn wait_for_power_off(child: &mut Child) -> Result<()> {
    let deadline = Instant::now() + POWER_OFF_TIMEOUT;
    loop {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(Error::unavailable(
                "the population boot did not power off after unpacking",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn kill(child: &mut Child) {
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests;
