//! The helper's logic: a hypervisor, a proxy from the inherited listener to
//! the guest's vsock socket, and a watcher that records the exit code.

use std::fs::{self, OpenOptions};
use std::io::BufReader;
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use clankerd_proto::guest::{Event, ExitAcknowledgment, ExitObserver, METHOD_EVENTS};
use clankerd_proto::spawn::{
    BOOT_GUESTD, BOOT_WORKLOAD, GUEST_VSOCK_PORT, HOST_VSOCK_PORT, SpawnSpec,
};
use clankerd_proto::varlink::{self, Call, Reply};

const BLOCK_ID_ROOT: &str = "root";

fn volume_block_id(index: usize) -> String {
    format!("volume{index}")
}

/// What actually runs the guest.
pub trait Hypervisor {
    /// Runs the guest to completion. Real hypervisors never return `Ok`
    /// (libkrun exits the process); a failure to start returns `Err`.
    fn boot(&self, spec: &SpawnSpec) -> Result<(), String>;
}

/// libkrun, with guestd as PID 1 from the boot directory.
pub struct Libkrun;

impl Hypervisor for Libkrun {
    fn boot(&self, spec: &SpawnSpec) -> Result<(), String> {
        let mut cfg = libkrun_sys::BootConfig::new(&spec.boot_dir, format!("/{BOOT_GUESTD}"));
        cfg.argv = if spec.populate {
            vec![
                "--populate".into(),
                "--vsock-port".into(),
                GUEST_VSOCK_PORT.to_string(),
            ]
        } else {
            let mut argv = vec![
                "--config".into(),
                format!("/{BOOT_WORKLOAD}"),
                "--vsock-port".into(),
                GUEST_VSOCK_PORT.to_string(),
                "--host-vsock-port".into(),
                HOST_VSOCK_PORT.to_string(),
            ];
            if spec.boot_disk.is_some() {
                argv.push("--boot".into());
            }
            argv
        };
        cfg.argv
            .extend(["--guest-management-environment-root".into(), "/".into()]);
        if let Some(disk) = &spec.boot_disk {
            cfg.disks.push(libkrun_sys::Disk {
                block_id: BLOCK_ID_ROOT.into(),
                path: disk.clone(),
                read_only: false,
            });
        }
        for (index, disk) in spec.volume_disks.iter().enumerate() {
            cfg.disks.push(libkrun_sys::Disk {
                block_id: volume_block_id(index),
                path: disk.clone(),
                read_only: false,
            });
        }
        cfg.shares = spec
            .shares
            .iter()
            .map(|s| libkrun_sys::Share {
                tag: s.tag.clone(),
                path: s.path.clone(),
                semantics: s.semantics,
                read_only: s.read_only,
            })
            .collect();
        cfg.env = vec!["KRUN_INIT_PID1=1".into()];

        cfg.console_log = Some(spec.console_log.clone());
        let _network_owner = if let Some(device) = &spec.network_device
            && !spec.populate
        {
            let interface = libclankerd::network::NetworkInterfaceHandle::open(device)
                .map_err(|error| format!("attaching native Ethernet socket: {error}"))?;
            cfg.network_devices.push(libkrun_sys::NetworkDevice {
                socket: interface.packet,
                mac: device.mac,
            });
            Some(interface.connection)
        } else {
            None
        };
        cfg.vsock_ports = vec![
            libkrun_sys::VsockPort {
                port: GUEST_VSOCK_PORT,
                host_socket: spec.vsock_socket.clone(),
                listen: true,
            },
            libkrun_sys::VsockPort {
                port: HOST_VSOCK_PORT,
                host_socket: spec.host_socket.clone(),
                listen: false,
            },
        ];
        cfg.cpus = spec.cpus;
        cfg.memory_mib = spec.memory_mib;
        libkrun_sys::boot(cfg)
            .map(|never| match never {})
            .map_err(|e| e.to_string())
    }
}

/// Internal: for clankerd's own tests. Not supported. The guestd at this path as a
/// local process, serving on `vsock_socket` like libkrun would.
pub struct InternalLocalGuestd(pub PathBuf);

impl Hypervisor for InternalLocalGuestd {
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

/// Serves the machine: proxy connections from `listener` to the guest and
/// record its exit code, while `hypervisor` runs the guest.
pub fn run(
    spec: &SpawnSpec,
    listener: UnixListener,
    hypervisor: &dyn Hypervisor,
) -> Result<(), String> {
    let _forwarding = spec
        .forwarding
        .as_ref()
        .map(|config| {
            libclankerd::forwarding::ForwardingServer::start(
                config,
                spec.vsock_socket.clone(),
                spec.host_socket.clone(),
            )
            .map_err(|e| e.to_string())
        })
        .transpose()?;
    let guest_socket = spec.vsock_socket.clone();
    std::thread::spawn(move || proxy(listener, guest_socket));
    if !spec.populate {
        let (guest_socket, exit_file) = (spec.vsock_socket.clone(), spec.exit_file.clone());
        std::thread::spawn(move || record_exit(&guest_socket, &exit_file));
    }
    hypervisor.boot(spec)
}

/// Accepts connections and pipes each one to the guest's socket. A guest that
/// is not listening yet makes the connection close, which clients retry.
fn proxy(listener: UnixListener, guest_socket: std::path::PathBuf) {
    for client in listener.incoming().flatten() {
        let guest_socket = guest_socket.clone();
        std::thread::spawn(move || {
            let Ok(upstream) = UnixStream::connect(&guest_socket) else {
                return;
            };
            pipe(client, upstream);
        });
    }
}

fn pipe(a: UnixStream, b: UnixStream) {
    let (Ok(mut a_read), Ok(mut b_read)) = (a.try_clone(), b.try_clone()) else {
        return;
    };
    let (mut a_write, mut b_write) = (a, b);
    let forward = std::thread::spawn(move || {
        let _ = std::io::copy(&mut a_read, &mut b_write);
        let _ = b_write.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut b_read, &mut a_write);
    let _ = a_write.shutdown(Shutdown::Write);
    let _ = forward.join();
}

/// Subscribes to the guest's events until it reports the workload's exit,
/// then writes the code to `exit_file`. Retries until the guest is up.
fn record_exit(guest_socket: &Path, exit_file: &Path) {
    loop {
        if let Some(code) = wait_for_exit(guest_socket) {
            let tmp = exit_file.with_extension("tmp");
            if let Err(error) =
                fs::write(&tmp, code.to_string()).and_then(|()| fs::rename(&tmp, exit_file))
            {
                eprintln!("clankerd-vmspawn: recording workload exit: {error}");
            } else if clankerd_proto::guest::acknowledge_exit(
                guest_socket,
                ExitAcknowledgment {
                    exit_code: code,
                    observer: ExitObserver::Recorded,
                },
            )
            .is_ok()
            {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_exit(guest_socket: &Path) -> Option<i32> {
    let mut conn = UnixStream::connect(guest_socket).ok()?;
    varlink::write(
        &mut conn,
        &Call {
            method: METHOD_EVENTS.into(),
            parameters: serde_json::Value::Null,
            more: true,
            upgrade: false,
        },
    )
    .ok()?;
    let mut reader = BufReader::new(conn);
    loop {
        let reply: Reply = varlink::read(&mut reader).ok()??;
        if reply.error.is_some() {
            return None;
        }
        if let Ok(Event::Exited { exit_code }) = serde_json::from_value(reply.parameters) {
            return Some(exit_code);
        }
    }
}
