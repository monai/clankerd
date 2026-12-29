//! One engine serves every call: repeated calls add no threads and no file
//! descriptors to the process. Alone in its binary, so no other test moves
//! the counts.

use clankerd_ffi::*;

#[cfg(target_os = "linux")]
fn thread_count() -> usize {
    std::fs::read_dir("/proc/self/task").expect("tasks").count()
}

#[cfg(target_os = "macos")]
fn thread_count() -> usize {
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: `info` is a plain C struct of exactly `size` bytes.
    unsafe {
        let mut info: libc::proc_taskinfo = std::mem::zeroed();
        let written = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        assert_eq!(written, size, "proc_pidinfo");
        info.pti_threadnum as usize
    }
}

fn fd_count() -> usize {
    let fds = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    std::fs::read_dir(fds).expect("fds").count()
}

#[test]
fn repeated_calls_add_no_threads_or_file_descriptors() {
    let scratch = tempfile::tempdir().expect("scratch dir");
    // SAFETY: single test in this binary.
    unsafe {
        std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1");
        std::env::set_var(
            "CLANKERD_INTERNAL_VMSPAWN",
            test_support::built_fake_vmspawn(),
        );
        std::env::set_var("CLANKERD_STATE_DIR", scratch.path().join("state"));
        std::env::set_var("CLANKERD_RUNTIME_DIR", scratch.path().join("runtime"));
        std::env::set_var("CLANKERD_CACHE_DIR", scratch.path().join("cache"));
    }
    let engine = engine_open(BridgeEngineOptions::default()).expect("engine open");
    let run = engine
        .machine_run(MachineRunArgs {
            detach: true,
            name: Some("m1".to_owned()),
            network: Some("none".to_owned()),
            image: "alpine:3.20".to_owned(),
            cmd: vec!["sleep".to_owned(), "600".to_owned()],
            ..Default::default()
        })
        .expect("detached run");
    let MachineRunResult::Detached(run) = run else {
        panic!("detached run");
    };
    assert!(run[0].success, "{run:?}");
    let ls = || {
        engine
            .machine_ls(MachineLsArgs { all: false })
            .expect("machine ls")
    };

    assert_eq!(ls().len(), 1, "one running machine");
    let before = (thread_count(), fd_count());
    for _ in 0..200 {
        ls();
    }
    let after = (thread_count(), fd_count());

    engine
        .machine_rm(MachineRmArgs {
            force: true,
            machines: vec!["m1".to_owned()],
        })
        .expect("machine rm");
    assert_eq!(
        after, before,
        "(threads, fds) after 200 more machine_ls calls"
    );
}
