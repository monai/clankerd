//! clankerd-vmspawn: one helper process per machine; runs libkrun.
//!
//! Usage: `clankerd-vmspawn --spec SPEC.json [--internal-hypervisor-guestd PATH]`
//!
//! The listening socket for the machine's guestd endpoint arrives on fd 3
//! (`LISTEN_FDS=1`). libkrun takes over this process and exits it when the
//! guest powers off, so the helper outlives whoever started it. Failures are
//! printed to stderr, which the starter collects in `vmspawn.log`.
//!
//! `--internal-hypervisor-guestd PATH` (hidden) runs the program at PATH as a local process
//! instead of booting a VM, for development and tests.

use std::os::fd::FromRawFd;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::ExitCode;

use clankerd_proto::listen_fds::FIRST_FD as LISTEN_FD;
use clankerd_proto::spawn::SpawnSpec;
#[cfg(not(clankerd_stable))]
use clankerd_vmspawn::InternalHypervisorGuestd;
use clankerd_vmspawn::{Hypervisor, Libkrun, run};

fn main() -> ExitCode {
    match real_main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("clankerd-vmspawn: {msg}");
            ExitCode::from(1)
        }
    }
}

fn real_main() -> Result<(), String> {
    let mut spec_path = None;
    #[cfg(not(clankerd_stable))]
    let mut internal_hypervisor_guestd = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--spec" => spec_path = args.next().map(PathBuf::from),
            #[cfg(not(clankerd_stable))]
            "--internal-hypervisor-guestd" => {
                let path = args
                    .next()
                    .ok_or("--internal-hypervisor-guestd needs a path")?;
                internal_hypervisor_guestd = Some(PathBuf::from(path));
            }
            "--volume-lock-fd" => {
                let fd = args
                    .next()
                    .ok_or("--volume-lock-fd needs a descriptor")?
                    .parse::<libc::c_int>()
                    .map_err(|error| error.to_string())?;
                // The lock must not outlive this process.
                if fd <= LISTEN_FD
                    || unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0
                {
                    return Err(format!("invalid inherited volume lock descriptor {fd}"));
                }
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let spec_path = spec_path.ok_or("--spec is required")?;
    let spec: SpawnSpec = std::fs::read(&spec_path)
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
        .map_err(|e| format!("reading {}: {e}", spec_path.display()))?;

    if std::env::var("LISTEN_FDS").ok().as_deref() != Some("1") {
        return Err("expected one socket via LISTEN_FDS".into());
    }
    let listener = unsafe { UnixListener::from_raw_fd(LISTEN_FD) };

    let hypervisor: Box<dyn Hypervisor> = Box::new(Libkrun);
    #[cfg(not(clankerd_stable))]
    let hypervisor: Box<dyn Hypervisor> = match internal_hypervisor_guestd {
        Some(path) => Box::new(InternalHypervisorGuestd(path)),
        None => hypervisor,
    };
    reserve_descriptor_capacity()?;
    run(&spec, listener, hypervisor.as_ref())
}

fn reserve_descriptor_capacity() -> Result<(), String> {
    let mut limits: libc::rlimit = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limits) } != 0 {
        return Err(format!(
            "reading VMM open-file limit: {}",
            std::io::Error::last_os_error()
        ));
    }
    let desired = limits.rlim_cur.max(4096.min(limits.rlim_max));
    if desired != limits.rlim_cur {
        limits.rlim_cur = desired;
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limits) } != 0 {
            return Err(format!(
                "reserving VMM descriptor capacity: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    eprintln!(
        "clankerd-vmspawn: open-file limit soft={} hard={}",
        limits.rlim_cur, limits.rlim_max
    );
    Ok(())
}
