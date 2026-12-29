use super::common;

use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use clankerd_proto::guest::{
    ERROR_CONFLICT, Event, METHOD_EVENTS, METHOD_LAUNCH_WORKLOAD, METHOD_MOUNTS_PREPARED,
    METHOD_STARTUP_COMPLETE,
};
use clankerd_proto::varlink::{self, Call, Reply};
use libclankerd::vmm::{BootHandle, BootSpec};
use libclankerd::{Engine, HostConfig, Mount, Vmm};
use serde_json::{Value, json};

fn initialization(machine_dir: &Path) -> Value {
    let record: Value =
        serde_json::from_slice(&std::fs::read(machine_dir.join("config.json")).unwrap()).unwrap();
    record["host_config"]["mounts"][0]["initialization"].clone()
}

fn expect(listener: &UnixListener, method: &str) -> UnixStream {
    let (mut socket, _) = listener.accept().unwrap();
    let call: Call = varlink::read(&mut BufReader::new(&mut socket))
        .unwrap()
        .unwrap();
    assert_eq!(call.method, method);
    socket
}

fn reply(socket: &mut UnixStream, parameters: Value, error: Option<&str>, continues: bool) {
    varlink::write(
        socket,
        &Reply {
            parameters,
            error: error.map(String::from),
            continues,
        },
    )
    .unwrap();
}

#[derive(Default)]
struct Guest {
    starts: AtomicUsize,
}

impl Vmm for Guest {
    fn initializes_volume_attachments(&self) -> bool {
        true
    }

    fn boot(
        &self,
        spec: &BootSpec,
        _locks: &libclankerd::vmm::VolumeLocks,
    ) -> libclankerd::Result<BootHandle> {
        assert!(spec.workload.has_pending_volume_attachments());
        let listener = UnixListener::bind(&spec.guest_socket)?;
        common::serve_forwarding_ready(spec);
        let machine_dir = spec.machine_dir.clone();
        let start = self.starts.fetch_add(1, Ordering::Relaxed);
        let mut helper = Command::new("sleep").arg("30").process_group(0).spawn()?;
        let pid = helper.id();
        std::thread::spawn(move || {
            let mut socket = expect(&listener, METHOD_MOUNTS_PREPARED);
            assert_eq!(initialization(&machine_dir), "pending");
            if start == 0 {
                reply(
                    &mut socket,
                    json!({"message": "seed copy failed"}),
                    Some(ERROR_CONFLICT),
                    false,
                );
            } else if start == 1 {
                let config = machine_dir.join("config.json");
                std::fs::rename(&config, machine_dir.join("saved-config.json")).unwrap();
                std::fs::create_dir(config).unwrap();
                reply(&mut socket, json!({}), None, false);
            } else {
                reply(&mut socket, json!({}), None, false);
                let mut launch = expect(&listener, METHOD_LAUNCH_WORKLOAD);
                assert_eq!(initialization(&machine_dir), "initialized");
                reply(&mut launch, json!({}), None, false);
                let mut events = expect(&listener, METHOD_EVENTS);
                reply(
                    &mut events,
                    serde_json::to_value(Event::Ready).unwrap(),
                    None,
                    true,
                );
                let mut complete = expect(&listener, METHOD_STARTUP_COMPLETE);
                reply(&mut complete, json!({}), None, false);
                reply(
                    &mut events,
                    serde_json::to_value(Event::Exited { exit_code: 0 }).unwrap(),
                    None,
                    false,
                );
                helper.kill().unwrap();
            }
            helper.wait().unwrap();
        });
        Ok(BootHandle { pid })
    }
}

#[test]
fn only_a_successfully_saved_mount_preparation_releases_the_workload() {
    let env = common::Env::new();
    let engine = Engine::new(env.config(Arc::new(Guest::default()))).unwrap();
    let machine = engine
        .create(
            Some("volume-init"),
            common::sh("true"),
            HostConfig {
                mounts: vec![Mount::volume("home", "/home/user")],
                ..Default::default()
            },
        )
        .unwrap();
    let dir = env.root().join("state/machines").join(machine.id());
    std::fs::write(dir.join("root.ext4"), []).unwrap();

    assert!(
        machine
            .start()
            .unwrap_err()
            .message()
            .contains("seed copy failed")
    );
    assert_eq!(initialization(&dir), "pending");

    let error = machine.start().unwrap_err();
    std::fs::remove_dir(dir.join("config.json")).unwrap();
    std::fs::rename(dir.join("saved-config.json"), dir.join("config.json")).unwrap();
    assert!(error.message().contains("Is a directory"), "{error}");
    assert_eq!(initialization(&dir), "pending");

    machine.start().unwrap();
    assert_eq!(initialization(&dir), "initialized");
}
