use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use clankerd_proto::listen_fds::FIRST_FD as LISTEN_FD;
use clankerd_proto::spawn::{BOOT_WORKLOAD, SpawnSpec};

use super::{BootHandle, BootSpec, Vmm, VolumeLocks};
use crate::config::{DEFAULT_CPUS, DEFAULT_MEMORY};
use crate::error::{Error, Result};
use crate::guest_management_environment::{BOOT_REQUIRED, place};

const SPEC_FILE: &str = "vmspawn.json";
const LOG_FILE: &str = "vmspawn.log";
const STATUS_FILE: &str = "vmspawn-exit";

/// Boots a machine through one `clankerd-vmspawn` helper process.
///
/// The machine directory gets a `boot/` directory (guestd plus its workload),
/// which the helper serves as the guest's root over virtio-fs. The guest
/// socket is created here and handed to the helper with `LISTEN_FDS`; the
/// helper runs in its own process group so it outlives this process.
#[derive(Debug, Clone)]
pub struct VmspawnVmm {
    vmspawn: PathBuf,
    guestd: Guestd,
}

#[derive(Debug, Clone)]
enum Guestd {
    GuestManagementEnvironment(PathBuf),
    #[cfg(not(clankerd_stable))]
    InternalHypervisor(PathBuf),
}

impl VmspawnVmm {
    /// Uses the host launcher and the packaged guest management environment.
    pub fn new(
        vmspawn: impl Into<PathBuf>,
        guest_management_environment: impl Into<PathBuf>,
    ) -> Self {
        VmspawnVmm {
            vmspawn: vmspawn.into(),
            guestd: Guestd::GuestManagementEnvironment(guest_management_environment.into()),
        }
    }

    /// Internal: for clankerd's own tests. Not supported. The helper runs the guestd at `path` as a local
    /// process instead of booting a VM, so the full path works on Linux. `boot/` holds only the
    /// workload.
    #[cfg(not(clankerd_stable))]
    pub fn internal_hypervisor_guestd(
        vmspawn: impl Into<PathBuf>,
        path: impl Into<PathBuf>,
    ) -> Self {
        VmspawnVmm {
            vmspawn: vmspawn.into(),
            guestd: Guestd::InternalHypervisor(path.into()),
        }
    }

    fn internal_hypervisor_guestd_path(&self) -> Option<&Path> {
        match &self.guestd {
            #[cfg(not(clankerd_stable))]
            Guestd::InternalHypervisor(path) => Some(path),
            Guestd::GuestManagementEnvironment(_) => None,
        }
    }

    #[cfg_attr(clankerd_stable, allow(irrefutable_let_patterns))]
    fn prepare_boot_dir(&self, boot: &Path, spec: &BootSpec) -> Result<()> {
        fs::create_dir_all(boot)?;
        if let Guestd::GuestManagementEnvironment(source) = &self.guestd {
            place(source, boot, BOOT_REQUIRED)?;
        }
        fs::create_dir_all(boot.join("etc/clankerd"))?;
        fs::write(
            boot.join(BOOT_WORKLOAD),
            serde_json::to_vec(&spec.workload)?,
        )?;
        Ok(())
    }
}

impl Vmm for VmspawnVmm {
    fn initializes_volume_attachments(&self) -> bool {
        self.internal_hypervisor_guestd_path().is_none()
    }

    fn boot(&self, spec: &BootSpec, locks: &VolumeLocks) -> Result<BootHandle> {
        if let Some(disk) = &spec.root_disk {
            crate::rootdisk::restore_root_capacity(disk, &spec.machine_dir)?;
        }
        let boot = spec.machine_dir.join("boot");
        self.prepare_boot_dir(&boot, spec)?;

        let spawn_spec = SpawnSpec {
            forwarding: Some(spec.forwarding.clone()),
            boot_dir: boot,
            console_log: spec.machine_dir.join(crate::machine::CONSOLE_LOG),
            exit_file: spec.exit_file.clone(),
            vsock_socket: spec.guest_socket.with_extension("vsock"),
            host_socket: spec.host_socket.clone(),
            cpus: spec.cpus.unwrap_or(DEFAULT_CPUS).min(255) as u8,
            memory_mib: (spec.memory.unwrap_or(DEFAULT_MEMORY) / (1024 * 1024)).max(128) as u32,
            boot_disk: spec.root_disk.clone(),
            populate: false,
            volume_disks: spec.volume_disks.clone(),
            shares: spec.shares.clone(),
            network_device: spec.network_device.clone(),
        };
        let spec_file = spec.machine_dir.join(SPEC_FILE);
        fs::write(&spec_file, serde_json::to_vec_pretty(&spawn_spec)?)?;

        match fs::remove_file(&spawn_spec.vsock_socket) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(Error::system(format!(
                    "removing stale libkrun listener {}: {e}",
                    spawn_spec.vsock_socket.display()
                )));
            }
        }
        let _ = fs::remove_file(&spec.guest_socket);
        let _ = fs::remove_file(spec.machine_dir.join(STATUS_FILE));
        let listener = UnixListener::bind(&spec.guest_socket)
            .map_err(|e| Error::system(format!("binding {}: {e}", spec.guest_socket.display())))?;
        let mut status_file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(spec.machine_dir.join(STATUS_FILE))?;
        let mut child = spawn_helper(
            &self.vmspawn,
            &spec_file,
            &spec.machine_dir.join(LOG_FILE),
            &listener,
            self.internal_hypervisor_guestd_path(),
            locks,
        )?;
        let pid = child.id();
        std::thread::spawn(move || {
            if let Ok(status) = child.wait() {
                let _ = status_file.write_all(status.to_string().as_bytes());
            }
        });
        Ok(BootHandle { pid })
    }

    fn check_alive(&self, spec: &BootSpec, handle: &BootHandle) -> Result<()> {
        if self.is_alive(handle) {
            return Ok(());
        }
        let log = fs::read_to_string(spec.machine_dir.join(LOG_FILE)).unwrap_or_default();
        let console = fs::read_to_string(spec.machine_dir.join(crate::machine::CONSOLE_LOG))
            .unwrap_or_default();
        let error = if log.trim().is_empty() && !console.trim().is_empty() {
            let lines: Vec<_> = console.lines().collect();
            Error::unavailable(format!(
                "guest exited before becoming ready (guest console: {})",
                lines[lines.len().saturating_sub(20)..].join(" | ")
            ))
        } else {
            explain_exit(&log)
        };
        let status = fs::read_to_string(spec.machine_dir.join(STATUS_FILE)).unwrap_or_default();
        Err(Error::new(
            error.kind(),
            format!(
                "workload boot: {}{}",
                error.message(),
                if status.is_empty() {
                    String::new()
                } else {
                    format!(" (helper {status})")
                }
            ),
        ))
    }
}

/// Starts `clankerd-vmspawn --spec spec_file` in its own process group, with
/// `listener` as its guest endpoint (`LISTEN_FDS`) and stdout/stderr going to
/// `log_path`.
pub(crate) fn spawn_helper(
    vmspawn: &Path,
    spec_file: &Path,
    log_path: &Path,
    listener: &UnixListener,
    internal_hypervisor_guestd: Option<&Path>,
    locks: &VolumeLocks,
) -> Result<Child> {
    let fd = listener.as_raw_fd();
    let lock_fds = locks
        .files()
        .iter()
        .map(|file| {
            let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, LISTEN_FD + 1) };
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(unsafe { OwnedFd::from_raw_fd(fd) })
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    let log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(log_path)?;
    let mut cmd = Command::new(vmspawn);
    cmd.arg("--spec").arg(spec_file);
    if let Some(path) = internal_hypervisor_guestd {
        cmd.arg("--internal-hypervisor-guestd").arg(path);
    }
    for fd in &lock_fds {
        cmd.arg("--volume-lock-fd").arg(fd.as_raw_fd().to_string());
    }
    cmd.env("LISTEN_FDS", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0);
    unsafe {
        cmd.pre_exec(move || {
            // std leaves the calling thread's signal mask in place on macOS;
            // an app thread that blocks signals would pass the block on to
            // the helper, its guest and the workload.
            let mut none = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
            libc::sigemptyset(none.as_mut_ptr());
            if libc::sigprocmask(libc::SIG_SETMASK, none.as_ptr(), std::ptr::null_mut()) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            for fd in &lock_fds {
                if libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            if fd == LISTEN_FD {
                let flags = libc::fcntl(LISTEN_FD, libc::F_GETFD);
                libc::fcntl(LISTEN_FD, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
            } else if libc::dup2(fd, LISTEN_FD) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.spawn().map_err(|e| {
        Error::unavailable(format!(
            "cannot start clankerd-vmspawn ({}): {e}",
            vmspawn.display()
        ))
    })
}

/// Turns the helper's captured stderr into what the developer should read.
pub(crate) fn explain_exit(log: &str) -> Error {
    if log.contains("Library not loaded") {
        return Error::unavailable(
            "installed host library could not be loaded; check native loader configuration (see vmspawn.log)",
        );
    }
    let tail: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = &tail[tail.len().saturating_sub(5)..];
    if tail.is_empty() {
        Error::unavailable(
            "clankerd-vmspawn exited before the guest became ready and printed nothing \
             (it may have crashed; see vmspawn.log in the machine directory)",
        )
    } else {
        Error::unavailable(format!(
            "clankerd-vmspawn exited before the guest became ready: {}",
            tail.join(" | ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    /// std keeps the caller's signal mask on macOS, so a host thread that
    /// blocks signals must not pass the block on: a stop sends SIGTERM.
    #[test]
    fn helper_starts_with_no_signals_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("helper");
        fs::write(&script, "#!/bin/sh\nkill -TERM $$\nexit 0\n").unwrap();
        fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let listener = UnixListener::bind(dir.path().join("guest.sock")).unwrap();

        let status = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let mut all = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
                    unsafe {
                        libc::sigfillset(all.as_mut_ptr());
                        libc::pthread_sigmask(libc::SIG_BLOCK, all.as_ptr(), std::ptr::null_mut());
                    }
                    spawn_helper(
                        &script,
                        &dir.path().join("spec.json"),
                        &dir.path().join("log"),
                        &listener,
                        None,
                        &VolumeLocks::default(),
                    )
                    .unwrap()
                    .wait()
                    .unwrap()
                })
                .join()
                .unwrap()
        });
        assert_eq!(status.signal(), Some(libc::SIGTERM), "{status}");
    }
}
