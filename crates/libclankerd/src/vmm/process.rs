use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{BootHandle, BootSpec, Vmm};
use crate::error::{Error, Result};

/// Internal: for clankerd's own tests. Not supported. Runs clankerd-guestd as a local process. The listening socket is created
/// here and handed over with the `LISTEN_FDS` convention; the process gets its
/// own session so it outlives the library, like a real VMM helper.
#[derive(Debug, Clone)]
pub struct InternalLocalProcessVmm {
    guestd: PathBuf,
}

impl InternalLocalProcessVmm {
    pub fn new(guestd: impl Into<PathBuf>) -> Self {
        InternalLocalProcessVmm {
            guestd: guestd.into(),
        }
    }
}

impl Vmm for InternalLocalProcessVmm {
    fn boot(&self, spec: &BootSpec, locks: &super::VolumeLocks) -> Result<BootHandle> {
        let config = spec.machine_dir.join("workload.json");
        fs::write(&config, serde_json::to_vec(&spec.workload)?)?;
        let console = OpenOptions::new()
            .create(true)
            .append(true)
            .open(spec.machine_dir.join(crate::machine::CONSOLE_LOG))?;

        let _ = fs::remove_file(&spec.guest_socket);
        let listener = UnixListener::bind(&spec.guest_socket)
            .map_err(|e| Error::system(format!("binding {}: {e}", spec.guest_socket.display())))?;
        let fd = listener.as_raw_fd();

        let mut cmd = Command::new(&self.guestd);
        cmd.arg("--config")
            .arg(&config)
            .arg("--exit-file")
            .arg(&spec.exit_file)
            .arg("--host-socket")
            .arg(&spec.host_socket)
            .env("LISTEN_FDS", "1")
            .stdin(Stdio::null())
            .stdout(console.try_clone()?)
            .stderr(console)
            .process_group(0);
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
        let mut child = cmd.spawn().map_err(|e| {
            Error::unavailable(format!("cannot start {}: {e}", self.guestd.display()))
        })?;
        let pid = child.id();
        let locks = locks.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            drop(locks);
        });
        Ok(BootHandle { pid })
    }
}
