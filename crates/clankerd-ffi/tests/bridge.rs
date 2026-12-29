//! Bridge test: drives every contract command through the generated
//! `clankerd-ffi` engine methods against the internal fake hypervisor.
//!
//! The one runtime conversion (typed record -> `parse_command` arguments)
//! can only fail here, so every command is called with valid arguments and
//! its typed result is checked against `vmctl`'s JSON for the same state.

#![cfg(not(clankerd_stable))]

use clankerd_commands::results::MountRecord;
use clankerd_ffi::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;

const IMAGE: &str = "alpine:3.20";

fn cli(
    state: &Path,
    runtime: &Path,
    cache: &Path,
    vmctl: &Path,
    fake_vmspawn: &Path,
    args: &[&str],
) -> std::process::Output {
    let mut command = Command::new(vmctl);
    command
        .args(["--state-dir", state.to_str().unwrap()])
        .args(["--runtime-dir", runtime.to_str().unwrap()])
        .args(["--cache-dir", cache.to_str().unwrap()])
        .args(args)
        .env("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1")
        .env("CLANKERD_INTERNAL_VMSPAWN", fake_vmspawn);
    command.output().expect("run vmctl")
}

fn cli_json(
    state: &Path,
    runtime: &Path,
    cache: &Path,
    vmctl: &Path,
    fake_vmspawn: &Path,
    args: &[&str],
) -> Value {
    let output = cli(state, runtime, cache, vmctl, fake_vmspawn, args);
    assert!(
        output.status.success(),
        "vmctl {args:?} failed: status={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "vmctl {args:?} JSON: {e}: {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn names(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("JSON array")
        .iter()
        .map(|item| item["name"].as_str().expect("name").to_owned())
        .collect()
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn mount_target(mount: &MountRecord) -> &str {
    match mount {
        MountRecord::Bind { target, .. } | MountRecord::Volume { target, .. } => target,
    }
}

#[test]
fn bridge_drives_every_command_through_generated_methods() {
    let scratch = tempfile::tempdir().expect("scratch dir");
    let runtime = scratch.path().join("runtime");
    let cache = scratch.path().join("cache");
    let vmctl = test_support::build_binary("vmctl");
    let fake_vmspawn = test_support::built_fake_vmspawn();
    // SAFETY: single test in this binary; environment is read when the
    // engine opens.
    unsafe {
        std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1");
        std::env::set_var("CLANKERD_INTERNAL_VMSPAWN", &fake_vmspawn);
        std::env::set_var("CLANKERD_RUNTIME_DIR", &runtime);
        std::env::set_var("CLANKERD_CACHE_DIR", &cache);
    }
    let state: PathBuf = match std::env::var_os("CLANKERD_STATE_DIR") {
        Some(state) if !state.is_empty() => PathBuf::from(state),
        _ => {
            let state = scratch.path().join("state");
            // SAFETY: single test, see above.
            unsafe { std::env::set_var("CLANKERD_STATE_DIR", &state) };
            state
        }
    };
    std::fs::create_dir_all(&state).expect("state dir");
    let engine = engine_open(BridgeEngineOptions::default()).expect("engine open");
    // Method name -> the arguments it was given a non-default value for.
    let mut called: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    // Every generated method is called through this, so coverage follows the call.
    macro_rules! call {
        ($engine:ident.$method:ident($record:ident { $($field:ident: $value:expr),* $(,)? })) => {{
            let args = $record { $($field: $value),* };
            let passed = called.entry(stringify!($method)).or_default();
            $(if !is_default(&args.$field) {
                passed.insert(stringify!($field));
            })*
            $engine.$method(args)
        }};
        ($engine:ident.$method:ident($args:expr)) => {{
            called.entry(stringify!($method)).or_default();
            $engine.$method($args)
        }};
    }
    // Host paths for the bind mounts and socket bindings.
    let share = scratch.path().join("share");
    std::fs::create_dir(&share).expect("share dir");
    let share = share.to_str().unwrap();
    let host_socket = scratch.path().join("host.sock");
    let _listener = UnixListener::bind(&host_socket).expect("host socket");
    let host_socket = host_socket.to_str().unwrap();

    assert!(
        call!(engine.volume_ls(VolumeLsArgs::default()))
            .expect("volume ls")
            .is_empty()
    );
    assert_eq!(
        cli_json(
            &state,
            &runtime,
            &cache,
            &vmctl,
            &fake_vmspawn,
            &["volume", "ls", "--output", "json"]
        ),
        serde_json::json!([])
    );
    let created = call!(engine.volume_create(VolumeCreateArgs {
        size: Some(1 << 20),
        name: "bridge-vol".to_owned(),
    }))
    .expect("volume create");
    assert_eq!(created.len(), 1, "{created:?}");
    assert!(created[0].success, "{created:?}");
    assert_eq!(created[0].id.as_deref(), Some("bridge-vol"));
    let inspected = call!(engine.volume_inspect(VolumeInspectArgs {
        names: vec!["bridge-vol".to_owned()],
    }))
    .expect("volume inspect");
    assert_eq!(inspected.records.len(), 1);
    assert_eq!(inspected.records[0].name, "bridge-vol");
    assert_eq!(inspected.records[0].disk_size, 1 << 20);
    let volumes = call!(engine.volume_ls(VolumeLsArgs::default())).expect("volume ls after create");
    assert_eq!(
        volumes.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        ["bridge-vol"]
    );
    assert_eq!(
        names(&cli_json(
            &state,
            &runtime,
            &cache,
            &vmctl,
            &fake_vmspawn,
            &["volume", "ls", "--output", "json"]
        )),
        ["bridge-vol"]
    );
    let err = call!(engine.volume_inspect(VolumeInspectArgs {
        names: vec!["no-such-volume".to_owned()],
    }))
    .expect_err("unknown volume inspect");
    assert_eq!(err.kind(), "NotFound", "{err:?}");

    assert!(
        call!(engine.network_ls(NetworkLsArgs::default()))
            .expect("network ls")
            .is_empty()
    );
    let created = call!(engine.network_create(NetworkCreateArgs {
        name: "bridge-net".to_owned(),
        mode: Some(NetworkMode::HostOnly),
        bridge_interface: None,
        subnet: vec!["192.168.120.0/24".to_owned()],
    }))
    .expect("network create");
    assert!(created[0].success, "{created:?}");
    assert!(created[0].id.is_some());
    let inspected = call!(engine.network_inspect(NetworkInspectArgs {
        names: vec!["bridge-net".to_owned()],
    }))
    .expect("network inspect");
    assert_eq!(inspected.records.len(), 1);
    assert_eq!(inspected.records[0].name, "bridge-net");
    assert_eq!(inspected.records[0].mode, "host-only");
    assert_eq!(inspected.records[0].ipv4.subnets.len(), 1);
    assert_eq!(
        inspected.records[0].ipv4.subnets[0].address,
        "192.168.120.0"
    );
    assert_eq!(inspected.records[0].ipv4.subnets[0].prefix_len, 24);
    let networks =
        call!(engine.network_ls(NetworkLsArgs::default())).expect("network ls after create");
    assert_eq!(
        networks.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
        ["bridge-net"]
    );
    assert_eq!(
        names(&cli_json(
            &state,
            &runtime,
            &cache,
            &vmctl,
            &fake_vmspawn,
            &["network", "ls", "--output", "json"]
        )),
        ["bridge-net"]
    );
    let err = call!(engine.network_inspect(NetworkInspectArgs {
        names: vec!["no-such-network".to_owned()],
    }))
    .expect_err("unknown network inspect");
    assert_eq!(err.kind(), "NotFound", "{err:?}");
    // The interface is only checked when a machine starts.
    let created = call!(engine.network_create(NetworkCreateArgs {
        name: "bridge-lan".to_owned(),
        mode: Some(NetworkMode::Bridged),
        bridge_interface: Some("en0".to_owned()),
        subnet: Vec::new(),
    }))
    .expect("bridged network create");
    assert!(created[0].success, "{created:?}");
    let inspected = call!(engine.network_inspect(NetworkInspectArgs {
        names: vec!["bridge-lan".to_owned()],
    }))
    .expect("bridged network inspect");
    assert_eq!(
        inspected.records[0].bridge_interface.as_deref(),
        Some("en0")
    );

    assert!(
        call!(engine.image_ls(ImageLsArgs { no_trunc: false }))
            .expect("image ls")
            .is_empty()
    );
    let image = call!(engine.image_pull(ImagePullArgs {
        image: IMAGE.to_owned(),
    }))
    .expect("image pull");
    assert!(image.id.starts_with("sha256:"), "{}", image.id);
    assert!(
        image.references.iter().any(|r| r.contains("alpine:3.20")),
        "{:?}",
        image.references
    );
    let images =
        call!(engine.image_ls(ImageLsArgs { no_trunc: true })).expect("image ls after pull");
    assert_eq!(
        images.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        [image.id.as_str()]
    );
    let cli_ids: Vec<String> = cli_json(
        &state,
        &runtime,
        &cache,
        &vmctl,
        &fake_vmspawn,
        &["image", "ls", "--output", "json"],
    )
    .as_array()
    .expect("image JSON array")
    .iter()
    .map(|item| item["id"].as_str().expect("id").to_owned())
    .collect();
    assert_eq!(cli_ids, [image.id]);

    assert!(
        call!(engine.machine_ls(MachineLsArgs { all: false }))
            .expect("machine ls")
            .is_empty()
    );
    assert!(
        call!(engine.machine_ls(MachineLsArgs { all: true }))
            .expect("machine ls --all")
            .is_empty()
    );
    let created = call!(engine.machine_create(MachineCreateArgs {
        name: Some("b1".to_owned()),
        env: vec!["BRIDGE=1".to_owned()],
        user: Some("0".to_owned()),
        workdir: Some("/".to_owned()),
        entrypoint: Some("sleep".to_owned()),
        interactive: true,
        tty: true,
        stop_signal: Some("TERM".to_owned()),
        network: Some("none".to_owned()),
        cpus: Some(2),
        memory: Some(512 << 20),
        pull: Some(PullPolicy::Missing),
        mount: vec!["type=volume,source=bridge-vol,target=/data".to_owned()],
        volume: vec![format!("{share}:/share")],
        socket: vec![format!("host={host_socket},guest=/run/a.sock")],
        image: IMAGE.to_owned(),
        cmd: vec!["3600".to_owned()],
    }))
    .expect("machine create");
    assert!(created[0].success, "{created:?}");
    let machine_id = created[0].id.clone().expect("machine id");
    let inspected = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine inspect");
    assert_eq!(inspected.records.len(), 1);
    assert_eq!(inspected.records[0].summary.id, machine_id);
    assert_eq!(inspected.records[0].summary.name, "b1");
    assert_eq!(inspected.records[0].summary.config.image, IMAGE);
    assert!(
        inspected.records[0]
            .summary
            .config
            .env
            .iter()
            .any(|e| e == "BRIDGE=1"),
        "{:?}",
        inspected.records[0].summary.config.env
    );
    assert_eq!(inspected.records[0].summary.state.status, "created");
    let config = &inspected.records[0].summary.config;
    assert_eq!(config.user, "0");
    assert_eq!(config.working_dir, "/");
    assert_eq!(config.entrypoint, ["sleep"]);
    assert_eq!(config.stop_signal, "TERM");
    assert!(config.tty && config.open_stdin, "{config:?}");
    let host = &inspected.records[0].summary.host_config;
    assert_eq!(
        host.mounts.iter().map(mount_target).collect::<Vec<_>>(),
        ["/data", "/share"]
    );
    assert_eq!(host.socket_bindings[0].host_path, host_socket);
    assert_eq!(host.socket_bindings[0].guest_path, "/run/a.sock");
    let cli_inspect = cli_json(
        &state,
        &runtime,
        &cache,
        &vmctl,
        &fake_vmspawn,
        &["machine", "inspect", "b1", "--output", "json"],
    );
    assert_eq!(cli_inspect[0]["id"], machine_id);
    assert_eq!(cli_inspect[0]["name"], "b1");
    assert_eq!(cli_inspect[0]["state"]["status"], "created");
    let listed = call!(engine.machine_ls(MachineLsArgs { all: true }))
        .expect("machine ls --all after create");
    assert_eq!(
        listed.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["b1"]
    );

    let updated = call!(engine.machine_update(MachineUpdateArgs {
        network: Some("none".to_owned()),
        cpus: Some(3),
        memory: Some(768 << 20),
        pull: Some(PullPolicy::Never),
        mount_add: vec![format!("type=bind,source={share},target=/added")],
        mount_remove: vec!["/share".to_owned()],
        socket_add: vec![format!("host={host_socket},guest=/run/b.sock")],
        socket_remove: vec!["/run/a.sock".to_owned()],
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine update");
    assert!(updated[0].success, "{updated:?}");
    let inspected = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine inspect after update");
    let host = &inspected.records[0].summary.host_config;
    assert_eq!(host.cpus, Some(3));
    assert_eq!(host.memory, Some(768 << 20));
    assert_eq!(host.pull_policy, "never");
    assert_eq!(
        host.mounts.iter().map(mount_target).collect::<Vec<_>>(),
        ["/data", "/added"]
    );
    assert_eq!(
        host.socket_bindings
            .iter()
            .map(|socket| socket.guest_path.as_str())
            .collect::<Vec<_>>(),
        ["/run/b.sock"]
    );
    // The fake guest has no socket listener, so a machine with a binding
    // cannot start: remove it again.
    let updated = call!(engine.machine_update(MachineUpdateArgs {
        network: None,
        cpus: None,
        memory: None,
        pull: None,
        mount_add: Vec::new(),
        mount_remove: Vec::new(),
        socket_add: Vec::new(),
        socket_remove: vec!["/run/b.sock".to_owned()],
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine update removing the socket");
    assert!(updated[0].success, "{updated:?}");

    let started = call!(engine.machine_start(MachineStartArgs {
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine start");
    assert!(started[0].success, "{started:?}");
    let running =
        call!(engine.machine_ls(MachineLsArgs { all: false })).expect("machine ls running");
    assert_eq!(
        running.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["b1"]
    );
    assert_eq!(running[0].state.status, "running");
    let exec = call!(engine.machine_exec(MachineExecArgs {
        interactive: false,
        tty: false,
        user: None,
        workdir: None,
        env: Vec::new(),
        machine: "b1".to_owned(),
        cmd: vec![
            "sh".to_owned(),
            "-c".to_owned(),
            "echo out; echo err >&2; exit 4".to_owned(),
        ],
    }))
    .expect("machine exec");
    let collected = exec.collect().expect("exec collect");
    assert_eq!(collected.stdout, b"out\n");
    assert_eq!(collected.stderr, b"err\n");
    assert_eq!(collected.exit_code, Some(4));
    let exec = call!(engine.machine_exec(MachineExecArgs {
        interactive: true,
        tty: true,
        user: Some("0".to_owned()),
        workdir: Some("/".to_owned()),
        env: vec!["EXEC=1".to_owned()],
        machine: "b1".to_owned(),
        cmd: vec![
            "sh".to_owned(),
            "-c".to_owned(),
            "pwd; echo $EXEC".to_owned(),
        ],
    }))
    .expect("machine exec in a terminal");
    let collected = exec.collect().expect("terminal exec collect");
    // A macOS terminal also echoes the end of input as `^D`.
    let stdout = String::from_utf8(collected.stdout).expect("terminal output");
    assert!(
        stdout.contains("/\r\n") && stdout.contains("1\r\n"),
        "{stdout:?}"
    );
    let logs = call!(engine.machine_logs(MachineLogsArgs {
        machine: "b1".to_owned(),
    }))
    .expect("machine logs");
    let collected = logs.collect().expect("logs collect");
    assert_eq!(collected.stderr, Vec::<u8>::new());
    assert_eq!(collected.exit_code, None);
    let cli_logs = cli(
        &state,
        &runtime,
        &cache,
        &vmctl,
        &fake_vmspawn,
        &["machine", "logs", "b1"],
    );
    assert!(
        cli_logs.status.success(),
        "vmctl logs: {}",
        String::from_utf8_lossy(&cli_logs.stderr)
    );
    assert_eq!(collected.stdout, cli_logs.stdout);

    let stopped = call!(engine.machine_stop(MachineStopArgs {
        time: Some(10),
        machines: vec!["b1".to_owned(), "missing-b".to_owned()],
    }))
    .expect("machine stop batch");
    assert_eq!(stopped.len(), 2, "{stopped:?}");
    assert!(stopped[0].success, "{stopped:?}");
    assert!(!stopped[1].success, "{stopped:?}");
    let stop_error = stopped[1].error.as_ref().expect("stop error");
    assert_eq!(stop_error.kind, "NotFound", "{stopped:?}");
    assert!(
        call!(engine.machine_ls(MachineLsArgs { all: false }))
            .expect("running after stop")
            .is_empty()
    );

    assert!(
        call!(engine.machine_start(MachineStartArgs {
            machines: vec!["b1".to_owned()],
        }))
        .expect("machine start again")[0]
            .success
    );
    let killed = call!(engine.machine_kill(MachineKillArgs {
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine kill");
    assert!(killed[0].success, "{killed:?}");
    let inspected = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec!["b1".to_owned()],
    }))
    .expect("machine inspect after kill");
    assert_eq!(inspected.records[0].summary.state.exit_code, 137);

    let reimaged = call!(engine.machine_reimage(MachineReimageArgs {
        machine: "b1".to_owned(),
        image: IMAGE.to_owned(),
    }))
    .expect("machine reimage");
    assert!(reimaged[0].success, "{reimaged:?}");

    let detached = match call!(engine.machine_run(MachineRunArgs {
        detach: true,
        name: Some("b2".to_owned()),
        env: vec!["BRIDGE=2".to_owned()],
        user: Some("0".to_owned()),
        workdir: Some("/".to_owned()),
        entrypoint: Some("sleep".to_owned()),
        interactive: true,
        tty: true,
        stop_signal: Some("TERM".to_owned()),
        network: Some("none".to_owned()),
        cpus: Some(1),
        memory: Some(256 << 20),
        pull: Some(PullPolicy::Never),
        mount: vec![format!("type=bind,source={share},target=/bound")],
        volume: vec![format!("{share}:/share")],
        socket: Vec::new(),
        image: IMAGE.to_owned(),
        cmd: vec!["3600".to_owned()],
    }))
    .expect("machine run detached")
    {
        MachineRunResult::Detached(operations) => operations,
        _ => panic!("expected detached run"),
    };
    assert!(detached[0].success, "{detached:?}");
    let inspected = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec!["b2".to_owned()],
    }))
    .expect("machine inspect detached run");
    assert_eq!(inspected.records[0].summary.state.status, "running");
    assert!(
        call!(engine.machine_stop(MachineStopArgs {
            time: Some(10),
            machines: vec!["b2".to_owned()],
        }))
        .expect("stop detached run")[0]
            .success
    );

    // The start fails on the fake (no socket listener), so what shows the
    // binding arrived is the machine the run created.
    call!(engine.machine_run(MachineRunArgs {
        detach: true,
        name: Some("b3".to_owned()),
        env: Vec::new(),
        user: None,
        workdir: None,
        entrypoint: None,
        interactive: false,
        tty: false,
        stop_signal: None,
        network: Some("none".to_owned()),
        cpus: None,
        memory: None,
        pull: None,
        mount: Vec::new(),
        volume: Vec::new(),
        socket: vec![format!("host={host_socket},guest=/run/c.sock")],
        image: IMAGE.to_owned(),
        cmd: vec!["sleep".to_owned(), "3600".to_owned()],
    }))
    .expect("machine run with a socket");
    let inspected = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec!["b3".to_owned()],
    }))
    .expect("machine inspect run with a socket");
    assert_eq!(
        inspected.records[0].summary.host_config.socket_bindings[0].guest_path,
        "/run/c.sock"
    );

    let stream = match call!(engine.machine_run(MachineRunArgs {
        detach: false,
        name: Some("fg1".to_owned()),
        env: Vec::new(),
        user: None,
        workdir: None,
        entrypoint: Some("/bin/sh".to_owned()),
        interactive: false,
        tty: false,
        stop_signal: None,
        network: Some("none".to_owned()),
        cpus: None,
        memory: None,
        pull: None,
        mount: Vec::new(),
        volume: Vec::new(),
        socket: Vec::new(),
        image: IMAGE.to_owned(),
        cmd: vec![
            "-c".to_owned(),
            "echo fg-out; echo fg-err >&2; exit 3".to_owned(),
        ],
    }))
    .expect("machine run foreground")
    {
        MachineRunResult::Foreground(stream) => stream,
        _ => panic!("expected foreground run stream"),
    };
    let collected = stream.collect().expect("foreground collect");
    assert_eq!(collected.stdout, b"fg-out\n");
    assert_eq!(collected.stderr, b"fg-err\n");
    assert_eq!(collected.exit_code, Some(3));
    let err = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec!["fg1".to_owned()],
    }))
    .expect_err("foreground machine is removed after collect");
    assert_eq!(err.kind(), "NotFound", "{err:?}");

    let name = "no-such-machine";
    let err = call!(engine.machine_inspect(MachineInspectArgs {
        machines: vec![name.to_owned()],
    }))
    .expect_err("unknown machine inspect");
    assert!(matches!(err, ClankerdError::NotFound { .. }), "{err:?}");
    assert_eq!(err.kind(), "NotFound");
    let cli_output = cli(
        &state,
        &runtime,
        &cache,
        &vmctl,
        &fake_vmspawn,
        &["machine", "inspect", name, "--output", "json"],
    );
    assert_eq!(cli_output.stdout, b"[]\n");
    let diagnostic: Value = serde_json::from_slice(&cli_output.stderr).unwrap_or_else(|e| {
        panic!(
            "CLI inspect diagnostic: {e}: {}",
            String::from_utf8_lossy(&cli_output.stderr)
        )
    });
    assert_eq!(diagnostic["kind"], "NotFound");
    assert_eq!(
        err.message(),
        diagnostic["message"]
            .as_str()
            .expect("CLI diagnostic message")
    );

    assert!(
        call!(engine.machine_rm(MachineRmArgs {
            force: true,
            machines: vec!["b1".to_owned(), "b2".to_owned(), "b3".to_owned()],
        }))
        .expect("machine rm")
        .iter()
        .all(|op| op.success)
    );
    assert!(
        call!(engine.network_rm(NetworkRmArgs {
            names: vec!["bridge-net".to_owned(), "bridge-lan".to_owned()],
        }))
        .expect("network rm")
        .iter()
        .all(|op| op.success)
    );
    assert!(
        call!(engine.volume_rm(VolumeRmArgs {
            names: vec!["bridge-vol".to_owned()],
        }))
        .expect("volume rm")[0]
            .success
    );
    assert!(
        call!(engine.image_rm(ImageRmArgs {
            force: true,
            images: vec![IMAGE.to_owned()],
        }))
        .expect("image rm")[0]
            .success
    );

    assert!(
        call!(engine.machine_ls(MachineLsArgs { all: true }))
            .expect("final machine ls")
            .is_empty()
    );
    assert!(
        call!(engine.network_ls(NetworkLsArgs::default()))
            .expect("final network ls")
            .is_empty()
    );
    assert!(
        call!(engine.volume_ls(VolumeLsArgs::default()))
            .expect("final volume ls")
            .is_empty()
    );
    assert!(
        call!(engine.image_ls(ImageLsArgs { no_trunc: false }))
            .expect("final image ls")
            .is_empty()
    );

    // The test is unprivileged: install and uninstall must refuse.
    for (action, operations) in [
        (
            "install",
            call!(engine.helper_install(HelperInstallArgs::default())),
        ),
        (
            "uninstall",
            call!(engine.helper_uninstall(HelperUninstallArgs::default())),
        ),
    ] {
        let operations = operations.expect("helper operation");
        let error = operations[0].error.as_ref().expect("needs root");
        assert!(
            error
                .message
                .contains(&format!("network helper {action} requires root")),
            "{error:?}"
        );
    }
    let status = call!(engine.helper_status(HelperStatusArgs::default())).expect("helper status");
    assert_eq!(status.version, env!("CARGO_PKG_VERSION"));

    let mut gaps = Vec::new();
    for (resource, action, arguments) in GENERATED_COMMANDS {
        match called.get(format!("{resource}_{action}").as_str()) {
            None => gaps.push(format!("{resource} {action}: never called")),
            Some(passed) => gaps.extend(
                arguments
                    .iter()
                    .filter(|argument| !passed.contains(*argument))
                    .map(|argument| format!("{resource} {action}: {argument} never passed")),
            ),
        }
    }
    assert!(
        gaps.is_empty(),
        "bridge test misses generated commands or arguments:\n{}",
        gaps.join("\n")
    );
}
