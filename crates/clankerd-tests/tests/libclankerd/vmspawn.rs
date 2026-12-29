//! Seam A over the real production path: Engine -> VmspawnVmm -> the
//! clankerd-vmspawn helper process -> guestd from a boot directory.
//!
//! Only the hypervisor is replaced: on Linux `clankerd-vmspawn --internal-guestd`
//! runs the boot directory's guestd as a local process where macOS would call
//! libkrun. Failure cases use scripts standing in for a vmspawn that dies.

use super::common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use libclankerd::vmm::VmspawnVmm;
use libclankerd::{ErrorKind, MachineStatus};

fn internal_guestd_vmm() -> Arc<VmspawnVmm> {
    Arc::new(
        VmspawnVmm::new(vmspawn_path(), guest_management_environment_source())
            .internal_guestd(guestd_path()),
    )
}

fn script(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("fake-vmspawn");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn missing_installed_libkrun_fails_fast_with_loader_instructions() {
    let env = Env::new();
    let fake = script(
        env.root(),
        "echo 'dyld[42]: Library not loaded: @rpath/libkrun.1.dylib' >&2; exit 1",
    );
    let vmm = Arc::new(
        VmspawnVmm::new(fake, guest_management_environment_source()).internal_guestd(guestd_path()),
    );
    let mut cfg = env.config(vmm);
    cfg.start_timeout = Duration::from_secs(20);
    let engine = libclankerd::Engine::new(cfg).unwrap();
    let m = create(&engine, "nolib", "exit 0");

    let began = Instant::now();
    let err = m.start().unwrap_err();
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "should not wait for the start timeout"
    );
    assert_eq!(err.kind(), ErrorKind::Unavailable);
    assert!(err.message().contains("installed host library"), "{err}");
    assert!(err.message().contains("native loader"), "{err}");
    assert_eq!(m.inspect().unwrap().state.status, MachineStatus::Created);
}

#[test]
fn helper_failure_text_reaches_the_caller() {
    let env = Env::new();
    let fake = script(
        env.root(),
        "echo 'clankerd-vmspawn: the hypervisor entitlement is missing: sign it' >&2; exit 1",
    );
    let engine = libclankerd::Engine::new(env.config(Arc::new(
        VmspawnVmm::new(fake, guest_management_environment_source()).internal_guestd(guestd_path()),
    )))
    .unwrap();
    let m = create(&engine, "noent", "exit 0");
    let err = m.start().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unavailable);
    assert!(
        err.message().contains("hypervisor entitlement is missing"),
        "{err}"
    );
}

#[test]
fn guest_console_errors_explain_a_helper_that_exits_successfully() {
    let env = Env::new();
    let fake = script(
        env.root(),
        "echo 'clankerd-guestd: mount ext4 /dev/vda: Invalid argument' > \"$(dirname \"$2\")/console.log\"; exit 0",
    );
    let engine = libclankerd::Engine::new(env.config(Arc::new(
        VmspawnVmm::new(fake, guest_management_environment_source()).internal_guestd(guestd_path()),
    )))
    .unwrap();
    let m = create(&engine, "guest-failed", "exit 0");
    let err = m.start().unwrap_err();
    assert!(
        err.message()
            .contains("mount ext4 /dev/vda: Invalid argument"),
        "{err}"
    );
    assert!(!err.message().contains("may have crashed"), "{err}");
}

#[test]
fn startup_acknowledgment_failure_leaves_a_terminal_retryable_machine() {
    use clankerd_proto::guest::{Event, METHOD_STARTUP_COMPLETE};
    use clankerd_proto::varlink::{self, Call, Reply};
    use libclankerd::Vmm;
    use libclankerd::vmm::{BootHandle, BootSpec, VmspawnVmm};
    use std::os::unix::net::UnixListener;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct AckFailure {
        first: AtomicBool,
        disconnect: bool,
        inner: Arc<VmspawnVmm>,
    }
    impl Vmm for AckFailure {
        fn boot(
            &self,
            spec: &BootSpec,
            locks: &libclankerd::vmm::VolumeLocks,
        ) -> libclankerd::Result<BootHandle> {
            if !self.first.swap(false, Ordering::SeqCst) {
                return self.inner.boot(spec, locks);
            }
            let listener = UnixListener::bind(&spec.guest_socket)?;
            let disconnect = self.disconnect;
            std::thread::spawn(move || {
                let (mut events, _) = listener.accept().unwrap();
                let _: Call = varlink::read(&mut std::io::BufReader::new(&mut events))
                    .unwrap()
                    .unwrap();
                varlink::write(
                    &mut events,
                    &Reply {
                        parameters: serde_json::to_value(Event::Ready).unwrap(),
                        continues: true,
                        error: None,
                    },
                )
                .unwrap();
                let (mut connection, _) = listener.accept().unwrap();
                let call: Call = varlink::read(&mut std::io::BufReader::new(&mut connection))
                    .unwrap()
                    .unwrap();
                assert_eq!(call.method, METHOD_STARTUP_COMPLETE);
                if !disconnect {
                    varlink::write(
                        &mut connection,
                        &Reply {
                            parameters: serde_json::json!({"message": "fake startup failure"}),
                            continues: false,
                            error: Some("io.clankerd.Guest.Unavailable".into()),
                        },
                    )
                    .unwrap();
                }
            });
            let mut child = Command::new("sleep")
                .arg("60")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            let pid = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(BootHandle { pid })
        }
    }
    for disconnect in [false, true] {
        let env = Env::new();
        let vmm = Arc::new(AckFailure {
            first: AtomicBool::new(true),
            disconnect,
            inner: internal_guestd_vmm(),
        });
        let engine = libclankerd::Engine::new(env.config(vmm)).unwrap();
        let machine = create(&engine, "retry", "exit 7");
        assert!(machine.start().is_err());
        let state = machine.inspect().unwrap().state;
        assert_eq!(state.status, MachineStatus::Dead);
        assert_eq!(state.pid, None);
        assert!(!state.error.is_empty());
        assert_eq!(
            common::finish_workload_and_stop(&machine)
                .unwrap()
                .exit_code,
            -1
        );
        machine.start().unwrap();
        assert_eq!(
            common::finish_workload_and_stop(&machine)
                .unwrap()
                .exit_code,
            7
        );
    }
}

#[test]
fn root_disk_capacity_and_contents_survive_discard_and_restart() {
    use std::io::{Read, Write};
    let missing = 65536;
    let env = Env::new();
    let engine = libclankerd::Engine::new(env.config(internal_guestd_vmm())).unwrap();
    let machine = create(&engine, "root", "sleep 60");
    let disk = env
        .root()
        .join("state/machines")
        .join(machine.id())
        .join(libclankerd::ROOT_DISK);
    let capacity = 32 * 1024 * 1024;
    let mut file = std::fs::File::create(&disk).unwrap();
    file.write_all(b"marker").unwrap();
    file.set_len(capacity).unwrap();
    machine.start().unwrap();
    for _ in 0..2 {
        machine.stop(Duration::from_secs(10)).unwrap();
        file.set_len(capacity - missing).unwrap();
        machine.start().unwrap();
        assert_eq!(std::fs::metadata(&disk).unwrap().len(), capacity);
        let mut marker = [0; 6];
        std::fs::File::open(&disk)
            .unwrap()
            .read_exact(&mut marker)
            .unwrap();
        assert_eq!(&marker, b"marker");
    }
    machine.stop(Duration::from_secs(10)).unwrap();
}

#[test]
fn configured_unix_socket_survives_library_exit_and_machine_restart() {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    let env = Env::new();
    let host = env.root().join("host.sock");
    let guest = env.root().join("guest.sock");
    let listener = UnixListener::bind(&host).unwrap();
    let service = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut conn, _) = listener.accept().unwrap();
            conn.write_all(b"hello").unwrap();
        }
    });
    let fetch = || {
        let mut conn = UnixStream::connect(&guest).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut response = [0; 5];
        conn.read_exact(&mut response).unwrap();
        assert_eq!(&response, b"hello");
    };
    {
        let engine = libclankerd::Engine::new(env.config(internal_guestd_vmm())).unwrap();
        let m = engine
            .create(
                Some("socket"),
                sh("sleep 60"),
                libclankerd::HostConfig {
                    socket_bindings: vec![libclankerd::SocketBinding {
                        guest_path: guest.clone(),
                        host_path: host,
                    }],
                    ..Default::default()
                },
            )
            .unwrap();
        m.start().unwrap();
        fetch();
    }
    fetch();
    let engine = libclankerd::Engine::new(env.config(internal_guestd_vmm())).unwrap();
    let m = engine.get("socket").unwrap();
    m.stop(Duration::from_secs(3)).unwrap();
    m.start().unwrap();
    fetch();
    m.remove(true).unwrap();
    service.join().unwrap();
}
