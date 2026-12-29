use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use clankerd_proto::spawn::{BOOT_WORKLOAD, SpawnSpec};

use crate::Hypervisor;

/// Internal: for clankerd's own tests. Not supported. The guestd at this path as a
/// local process, serving on `vsock_socket` like libkrun would.
pub struct InternalHypervisorGuestd(pub PathBuf);

impl Hypervisor for InternalHypervisorGuestd {
    fn boot(&self, spec: &SpawnSpec) -> Result<(), String> {
        let _ = fs::remove_file(&spec.vsock_socket);
        let listener = UnixListener::bind(&spec.vsock_socket)
            .map_err(|e| format!("binding {}: {e}", spec.vsock_socket.display()))?;
        let fd = listener.as_raw_fd();
        let console = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&spec.console_log)
            .map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&self.0);
        if spec.populate {
            cmd.arg("--populate")
                .arg("--guest-management-environment-root")
                .arg(&spec.boot_dir);
            if unsafe { libc::geteuid() } != 0 {
                cmd.arg("--lenient-ownership");
            }
        } else {
            cmd.arg("--config").arg(spec.boot_dir.join(BOOT_WORKLOAD));
        }
        cmd.arg("--host-socket")
            .arg(&spec.host_socket)
            .env("LISTEN_FDS", "1")
            .stdin(Stdio::null())
            .stdout(console.try_clone().map_err(|e| e.to_string())?)
            .stderr(console);
        unsafe {
            cmd.pre_exec(move || {
                if fd == 3 {
                    let flags = libc::fcntl(3, libc::F_GETFD);
                    libc::fcntl(3, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
                } else if libc::dup2(fd, 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        cmd.spawn()
            .and_then(|mut c| c.wait())
            .map_err(|e| format!("cannot run {}: {e}", self.0.display()))?;
        drop(listener);
        let _ = fs::remove_file(&spec.vsock_socket);
        Ok(())
    }
}
