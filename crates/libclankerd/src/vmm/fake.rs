use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{BootHandle, BootSpec, Vmm};
use crate::error::{Error, Result};

/// Internal: for clankerd's own tests. Not supported. Runs the fake guest (this same executable, in `--internal-fake-guest` mode) as a local process; the workload runs as a host process in a per-machine scratch directory and the root disk, when present, is a plain directory the fake ignores.
#[derive(Debug)]
pub struct InternalFakeVmm {
    guest: PathBuf,
}

impl InternalFakeVmm {
    /// Internal: for clankerd's own tests. Not supported. Creates a fake VMM whose guest is the given executable (usually the current executable).
    pub fn new(guest: impl Into<PathBuf>) -> Self {
        InternalFakeVmm {
            guest: guest.into(),
        }
    }
}

impl Vmm for InternalFakeVmm {
    fn boot(&self, spec: &BootSpec, _locks: &super::VolumeLocks) -> Result<BootHandle> {
        let scratch = spec.machine_dir.join("fake-scratch");
        fs::create_dir_all(&scratch)?;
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

        let mut cmd = Command::new(&self.guest);
        cmd.arg("--internal-fake-guest")
            .arg("--config")
            .arg(&config)
            .arg("--exit-file")
            .arg(&spec.exit_file)
            .arg("--scratch")
            .arg(&scratch)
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
            Error::unavailable(format!("cannot start {}: {e}", self.guest.display()))
        })?;
        let pid = child.id();
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(BootHandle { pid })
    }
}
