//! Bridge test: drives every contract command through the generated
//! `clankerd-ffi` engine methods against the internal fake hypervisor.
//!
//! The one runtime conversion (typed record -> `parse_command` arguments)
//! can only fail here, so every command is called with valid arguments and
//! its typed result is checked against `vmctl`'s JSON for the same state.

use clankerd_commands::describe_contract;
use clankerd_ffi::*;
use serde_json::Value;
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

fn expected_commands() -> Vec<(String, String)> {
    let contract = describe_contract();
    let mut expected = Vec::new();
    for resource in contract["command"]["commands"]
        .as_array()
        .expect("resources")
    {
        let Some(name) = resource["name"].as_str() else {
            continue;
        };
        if !matches!(name, "machine" | "image" | "network" | "volume") {
            continue; // shortcuts are not canonical resources
        }
        for action in resource["commands"].as_array().expect("actions") {
            expected.push((
                name.to_owned(),
                action["name"].as_str().expect("action").to_owned(),
            ));
        }
    }
    expected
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
    let mut called: Vec<(&str, &str)> = Vec::new();
    let mut mark = |resource: &'static str, action: &'static str| called.push((resource, action));

    mark("volume", "ls");
    assert!(
        engine
            .volume_ls(VolumeLsArgs::default())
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
    mark("volume", "create");
    let created = engine
        .volume_create(VolumeCreateArgs {
            size: Some(1 << 20),
            name: "bridge-vol".to_owned(),
        })
        .expect("volume create");
    assert_eq!(created.len(), 1, "{created:?}");
    assert!(created[0].success, "{created:?}");
    assert_eq!(created[0].id.as_deref(), Some("bridge-vol"));
    mark("volume", "inspect");
    let inspected = engine
        .volume_inspect(VolumeInspectArgs {
            names: vec!["bridge-vol".to_owned()],
        })
        .expect("volume inspect");
    assert_eq!(inspected.records.len(), 1);
    assert_eq!(inspected.records[0].name, "bridge-vol");
    assert_eq!(inspected.records[0].disk_size, 1 << 20);
    mark("volume", "ls");
    let volumes = engine
        .volume_ls(VolumeLsArgs::default())
        .expect("volume ls after create");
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
    let err = engine
        .volume_inspect(VolumeInspectArgs {
            names: vec!["no-such-volume".to_owned()],
        })
        .expect_err("unknown volume inspect");
    assert_eq!(err.kind(), "NotFound", "{err:?}");

    mark("network", "ls");
    assert!(
        engine
            .network_ls(NetworkLsArgs::default())
            .expect("network ls")
            .is_empty()
    );
    mark("network", "create");
    let created = engine
        .network_create(NetworkCreateArgs {
            name: "bridge-net".to_owned(),
            mode: Some(NetworkMode::HostOnly),
            bridge_interface: None,
            subnet: vec!["192.168.120.0/24".to_owned()],
        })
        .expect("network create");
    assert!(created[0].success, "{created:?}");
    assert!(created[0].id.is_some());
    mark("network", "inspect");
    let inspected = engine
        .network_inspect(NetworkInspectArgs {
            names: vec!["bridge-net".to_owned()],
        })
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
    mark("network", "ls");
    let networks = engine
        .network_ls(NetworkLsArgs::default())
        .expect("network ls after create");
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
    let err = engine
        .network_inspect(NetworkInspectArgs {
            names: vec!["no-such-network".to_owned()],
        })
        .expect_err("unknown network inspect");
    assert_eq!(err.kind(), "NotFound", "{err:?}");

    mark("image", "ls");
    assert!(
        engine
            .image_ls(ImageLsArgs { no_trunc: false })
            .expect("image ls")
            .is_empty()
    );
    mark("image", "pull");
    let image = engine
        .image_pull(ImagePullArgs {
            image: IMAGE.to_owned(),
        })
        .expect("image pull");
    assert!(image.id.starts_with("sha256:"), "{}", image.id);
    assert!(
        image.references.iter().any(|r| r.contains("alpine:3.20")),
        "{:?}",
        image.references
    );
    mark("image", "ls");
    let images = engine
        .image_ls(ImageLsArgs { no_trunc: false })
        .expect("image ls after pull");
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

    mark("machine", "ls");
    assert!(
        engine
            .machine_ls(MachineLsArgs { all: false })
            .expect("machine ls")
            .is_empty()
    );
    assert!(
        engine
            .machine_ls(MachineLsArgs { all: true })
            .expect("machine ls --all")
            .is_empty()
    );
    mark("machine", "create");
    let created = engine
        .machine_create(MachineCreateArgs {
            name: Some("b1".to_owned()),
            env: vec!["BRIDGE=1".to_owned()],
            user: None,
            workdir: None,
            entrypoint: None,
            interactive: false,
            tty: false,
            stop_signal: None,
            network: Some("none".to_owned()),
            cpus: Some(2),
            memory: Some(512 << 20),
            pull: Some(PullPolicy::Missing),
            mount: Vec::new(),
            volume: Vec::new(),
            socket: Vec::new(),
            image: IMAGE.to_owned(),
            cmd: vec!["sleep".to_owned(), "3600".to_owned()],
        })
        .expect("machine create");
    assert!(created[0].success, "{created:?}");
    let machine_id = created[0].id.clone().expect("machine id");
    mark("machine", "inspect");
    let inspected = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["b1".to_owned()],
        })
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
    mark("machine", "ls");
    let listed = engine
        .machine_ls(MachineLsArgs { all: true })
        .expect("machine ls --all after create");
    assert_eq!(
        listed.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["b1"]
    );

    mark("machine", "update");
    let updated = engine
        .machine_update(MachineUpdateArgs {
            network: None,
            cpus: Some(3),
            memory: None,
            pull: None,
            mount_add: Vec::new(),
            mount_remove: Vec::new(),
            socket_add: Vec::new(),
            socket_remove: Vec::new(),
            machines: vec!["b1".to_owned()],
        })
        .expect("machine update");
    assert!(updated[0].success, "{updated:?}");
    mark("machine", "inspect");
    let inspected = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["b1".to_owned()],
        })
        .expect("machine inspect after update");
    assert_eq!(inspected.records[0].summary.host_config.cpus, Some(3));

    mark("machine", "start");
    let started = engine
        .machine_start(MachineStartArgs {
            machines: vec!["b1".to_owned()],
        })
        .expect("machine start");
    assert!(started[0].success, "{started:?}");
    mark("machine", "ls");
    let running = engine
        .machine_ls(MachineLsArgs { all: false })
        .expect("machine ls running");
    assert_eq!(
        running.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["b1"]
    );
    assert_eq!(running[0].state.status, "running");
    mark("machine", "exec");
    let exec = engine
        .machine_exec(MachineExecArgs {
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
        })
        .expect("machine exec");
    let collected = exec.collect().expect("exec collect");
    assert_eq!(collected.stdout, b"out\n");
    assert_eq!(collected.stderr, b"err\n");
    assert_eq!(collected.exit_code, Some(4));
    mark("machine", "logs");
    let logs = engine
        .machine_logs(MachineLogsArgs {
            machine: "b1".to_owned(),
        })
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

    mark("machine", "stop");
    let stopped = engine
        .machine_stop(MachineStopArgs {
            time: Some(10),
            machines: vec!["b1".to_owned(), "missing-b".to_owned()],
        })
        .expect("machine stop batch");
    assert_eq!(stopped.len(), 2, "{stopped:?}");
    assert!(stopped[0].success, "{stopped:?}");
    assert!(!stopped[1].success, "{stopped:?}");
    let stop_error = stopped[1].error.as_ref().expect("stop error");
    assert_eq!(stop_error.kind, "NotFound", "{stopped:?}");
    assert!(
        engine
            .machine_ls(MachineLsArgs { all: false })
            .expect("running after stop")
            .is_empty()
    );

    mark("machine", "start");
    assert!(
        engine
            .machine_start(MachineStartArgs {
                machines: vec!["b1".to_owned()],
            })
            .expect("machine start again")[0]
            .success
    );
    mark("machine", "kill");
    let killed = engine
        .machine_kill(MachineKillArgs {
            machines: vec!["b1".to_owned()],
        })
        .expect("machine kill");
    assert!(killed[0].success, "{killed:?}");
    mark("machine", "inspect");
    let inspected = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["b1".to_owned()],
        })
        .expect("machine inspect after kill");
    assert_eq!(inspected.records[0].summary.state.exit_code, 137);

    mark("machine", "reimage");
    let reimaged = engine
        .machine_reimage(MachineReimageArgs {
            machine: "b1".to_owned(),
            image: IMAGE.to_owned(),
        })
        .expect("machine reimage");
    assert!(reimaged[0].success, "{reimaged:?}");

    mark("machine", "run");
    let detached = match engine
        .machine_run(MachineRunArgs {
            detach: true,
            name: Some("b2".to_owned()),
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
            socket: Vec::new(),
            image: IMAGE.to_owned(),
            cmd: vec!["sleep".to_owned(), "3600".to_owned()],
        })
        .expect("machine run detached")
    {
        MachineRunResult::Detached(operations) => operations,
        _ => panic!("expected detached run"),
    };
    assert!(detached[0].success, "{detached:?}");
    mark("machine", "inspect");
    let inspected = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["b2".to_owned()],
        })
        .expect("machine inspect detached run");
    assert_eq!(inspected.records[0].summary.state.status, "running");
    mark("machine", "stop");
    assert!(
        engine
            .machine_stop(MachineStopArgs {
                time: Some(10),
                machines: vec!["b2".to_owned()],
            })
            .expect("stop detached run")[0]
            .success
    );

    mark("machine", "run");
    let stream = match engine
        .machine_run(MachineRunArgs {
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
        })
        .expect("machine run foreground")
    {
        MachineRunResult::Foreground(stream) => stream,
        _ => panic!("expected foreground run stream"),
    };
    let collected = stream.collect().expect("foreground collect");
    assert_eq!(collected.stdout, b"fg-out\n");
    assert_eq!(collected.stderr, b"fg-err\n");
    assert_eq!(collected.exit_code, Some(3));
    mark("machine", "inspect");
    let err = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec!["fg1".to_owned()],
        })
        .expect_err("foreground machine is removed after collect");
    assert_eq!(err.kind(), "NotFound", "{err:?}");

    mark("machine", "inspect");
    let name = "no-such-machine";
    let err = engine
        .machine_inspect(MachineInspectArgs {
            machines: vec![name.to_owned()],
        })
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

    mark("machine", "rm");
    assert!(
        engine
            .machine_rm(MachineRmArgs {
                force: false,
                machines: vec!["b1".to_owned(), "b2".to_owned()],
            })
            .expect("machine rm")
            .iter()
            .all(|op| op.success)
    );
    mark("network", "rm");
    assert!(
        engine
            .network_rm(NetworkRmArgs {
                names: vec!["bridge-net".to_owned()],
            })
            .expect("network rm")[0]
            .success
    );
    mark("volume", "rm");
    assert!(
        engine
            .volume_rm(VolumeRmArgs {
                names: vec!["bridge-vol".to_owned()],
            })
            .expect("volume rm")[0]
            .success
    );
    mark("image", "rm");
    assert!(
        engine
            .image_rm(ImageRmArgs {
                force: false,
                images: vec![IMAGE.to_owned()],
            })
            .expect("image rm")[0]
            .success
    );

    assert!(
        engine
            .machine_ls(MachineLsArgs { all: true })
            .expect("final machine ls")
            .is_empty()
    );
    assert!(
        engine
            .network_ls(NetworkLsArgs::default())
            .expect("final network ls")
            .is_empty()
    );
    assert!(
        engine
            .volume_ls(VolumeLsArgs::default())
            .expect("final volume ls")
            .is_empty()
    );
    assert!(
        engine
            .image_ls(ImageLsArgs { no_trunc: false })
            .expect("final image ls")
            .is_empty()
    );

    for (resource, action) in expected_commands() {
        assert!(
            called.iter().any(|(r, a)| *r == resource && *a == action),
            "bridge test did not call {resource} {action} through a generated method"
        );
    }
    assert!(
        called.iter().any(|(r, a)| *r == "machine" && *a == "stop"),
        "bridge test did not call machine stop"
    );
}
