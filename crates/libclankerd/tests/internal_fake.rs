//! Internal fake hypervisor: populator unpacks a merged tar into a plain
//! directory, and the VMM runs the workload as a host process serving the
//! real guest protocol.

use std::path::Path;
use std::time::Duration;

use libclankerd::vmm::InternalFakeVmm;
use libclankerd::{
    BaseDiskPopulator, Engine, EngineConfig, HostConfig, InternalFakePopulator, MachineConfig,
    MachineStatus,
};

fn build_tar(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, contents) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        builder
            .append_data(&mut header, Path::new(name), contents.as_bytes())
            .unwrap();
    }
    builder.into_inner().unwrap()
}

#[test]
fn fake_populator_unpacks_into_a_plain_directory() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.ext4");
    std::fs::File::create(&base).unwrap();
    let populator = InternalFakePopulator::new();
    populator
        .populate(
            &base,
            1 << 30,
            &mut build_tar(&[("etc/hello", "hi\n"), ("usr/bin/tool", "x")]).as_slice(),
        )
        .unwrap();
    assert!(base.is_dir());
    assert_eq!(
        std::fs::read_to_string(base.join("etc/hello")).unwrap(),
        "hi\n"
    );
    assert!(base.join("usr/bin/tool").is_file());
    assert!(populator.cached_disk_valid(&base).unwrap());
}

#[test]
fn fake_populator_rejects_case_clashes_naming_both() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.ext4");
    std::fs::File::create(&base).unwrap();
    let err = InternalFakePopulator::new()
        .populate(
            &base,
            1 << 30,
            &mut build_tar(&[("Foo", "a"), ("foo", "b")]).as_slice(),
        )
        .unwrap_err();
    assert!(err.message().contains("Foo"), "{}", err.message());
    assert!(err.message().contains("foo"), "{}", err.message());
}

#[test]
fn fake_vmm_runs_workload_as_host_process_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let vmctl = test_support::build_binary("vmctl");
    let mut cfg = EngineConfig::new(dir.path().join("state"), dir.path().join("run"));
    cfg.vmm = std::sync::Arc::new(InternalFakeVmm::new(&vmctl));
    cfg.start_timeout = Duration::from_secs(20);
    let engine = Engine::new(cfg).unwrap();
    let machine = engine
        .create(
            Some("fake1"),
            MachineConfig {
                image: "placeholder:latest".into(),
                entrypoint: vec!["/bin/sh".into(), "-c".into()],
                cmd: vec!["echo hi; exit 3".into()],
                ..Default::default()
            },
            HostConfig::default(),
        )
        .unwrap();
    machine.start().unwrap();
    // Workload exits, but the machine stays running until stopped.
    let mut workload = None;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let info = machine.inspect().unwrap();
        assert_eq!(info.state.status, MachineStatus::Running);
        if matches!(
            info.workload,
            Some(libclankerd::WorkloadState::Exited { .. })
        ) {
            workload = info.workload;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        workload,
        Some(libclankerd::WorkloadState::Exited { exit_code: 3 })
    );
    assert!(String::from_utf8_lossy(&machine.logs().unwrap()).contains("hi"));
    machine.stop(Duration::from_secs(10)).unwrap();
    let state = machine.inspect().unwrap().state;
    assert_eq!(state.status, MachineStatus::Exited);
    assert!(state.finished_at.is_some());
    machine.remove(false).unwrap();
}
