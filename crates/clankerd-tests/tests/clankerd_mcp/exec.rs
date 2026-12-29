#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use libclankerd::vmm::VmspawnVmm;
use libclankerd::{Engine, EngineConfig, HostConfig, MachineConfig, MachineHandle};
use serde_json::{Value, json};

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn request(&mut self, method: &str, params: Value) -> Value {
        writeln!(
            self.input.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0", "id":1, "method":method, "params":params})
        )
        .unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name":name, "arguments":arguments}));
        assert_eq!(reply["error"], Value::Null, "{reply}");
        assert!(reply["result"]["structuredContent"].is_object(), "{reply}");
        reply["result"]["structuredContent"].clone()
    }

    fn exec(&mut self, script: &str, wait: u64, timeout: u64) -> Value {
        self.call(
            "machine_exec",
            json!({
                "machine":"exec-test", "cmd":["/bin/sh","-c",script],
                "wait_seconds":wait, "timeout_seconds":timeout
            }),
        )
    }

    fn poll_until(&mut self, job_id: &Value, mut done: impl FnMut(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let result = self.call("machine_exec_result", json!({"job_id":job_id}));
            if done(&result) {
                return result;
            }
            assert!(Instant::now() < deadline, "{result}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A running machine whose main process sleeps, ready for exec.
struct Running {
    machine: MachineHandle,
    state: PathBuf,
    guestd: PathBuf,
    vmspawn: PathBuf,
    environment: PathBuf,
    _dir: tempfile::TempDir,
}

impl Running {
    fn new() -> Self {
        let guestd = test_support::build_binary("clankerd-guestd");
        let dir = tempfile::Builder::new().prefix("mcp").tempdir().unwrap();
        let state = dir.path().join("state");
        let mut config = EngineConfig::scoped(&state);
        config.cache_dir = None;
        let vmspawn = test_support::build_binary("clankerd-vmspawn");
        let environment = dir.path().join("environment");
        test_support::write_guest_management_environment(&environment);
        config.vmm =
            Arc::new(VmspawnVmm::new(&vmspawn, &environment).internal_guestd(guestd.clone()));
        let engine = Engine::new(config).unwrap();
        let machine = engine
            .create(
                Some("exec-test"),
                MachineConfig {
                    image: "placeholder:latest".into(),
                    entrypoint: vec!["/bin/sleep".into()],
                    cmd: vec!["600".into()],
                    ..Default::default()
                },
                HostConfig::default(),
            )
            .unwrap();
        machine.start().unwrap();
        Self {
            machine,
            state,
            guestd,
            vmspawn,
            environment,
            _dir: dir,
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.machine.remove(true);
    }
}

struct Fixture {
    client: Client,
    _running: Arc<Running>,
}

impl Fixture {
    fn new() -> Self {
        static SHARED: Mutex<Weak<Running>> = Mutex::new(Weak::new());
        let running = crate::shared(&SHARED, Running::new);
        let mut child = Command::new(test_support::build_binary("clankerd-mcp"))
            .arg("--state-dir")
            .arg(&running.state)
            .env("CLANKERD_INTERNAL_LOCAL_GUESTD", &running.guestd)
            .env("CLANKERD_INTERNAL_VMSPAWN", &running.vmspawn)
            .env(
                "CLANKERD_INTERNAL_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
                &running.environment,
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = Client {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        let response = client.request(
            "initialize",
            json!({
                "protocolVersion":"2025-03-26", "capabilities":{},
                "clientInfo":{"name":"exec-tests", "version":"1"}
            }),
        );
        assert!(response.get("result").is_some(), "{response}");
        writeln!(
            client.input.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0", "method":"notifications/initialized"})
        )
        .unwrap();
        Self {
            client,
            _running: running,
        }
    }
}

#[test]
fn exec_returns_streams_and_status_at_once_or_as_a_resumable_cancellable_job() {
    let mut fixture = Fixture::new();
    let client = &mut fixture.client;
    let result = client.exec("printf hello; printf warning >&2; exit 7", 3, 5);
    assert_eq!(result["state"], "exited");
    assert_eq!(result["job_id"], Value::Null);
    assert_eq!(result["exit_code"], 7);
    assert_eq!(result["stdout"]["text"], "hello");
    assert_eq!(result["stderr"]["text"], "warning");
    assert_eq!(result["stdout"]["next_offset"], 5);

    let started = client.exec(
        "printf 'first'; sleep 2; printf 'second'; exec sleep 60",
        1,
        20,
    );
    assert_eq!(started["state"], "running");
    assert_eq!(started["stdout"]["text"], "first");
    let id = &started["job_id"];
    let result = client.call(
        "machine_exec_result",
        json!({
            "job_id":id, "stdout_offset":started["stdout"]["next_offset"], "wait_seconds":5
        }),
    );
    assert_eq!(result["state"], "running");
    assert_eq!(result["stdout"]["text"], "second");
    assert_eq!(result["stdout"]["offset"], 5);
    assert_eq!(result["stdout"]["next_offset"], 11);

    let cancelled = client.call(
        "machine_exec_result",
        json!({
            "job_id":id, "stdout_offset":result["stdout"]["next_offset"],
            "cancel":true, "wait_seconds":5
        }),
    );
    assert_eq!(cancelled["stdout"]["text"], "");
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(cancelled["signal"], 9);
}

#[test]
fn exec_times_out_and_reports_truncated_binary_output() {
    let mut fixture = Fixture::new();
    let client = &mut fixture.client;
    let result = client.exec("head -c 1000000 /dev/zero", 3, 5);
    assert_eq!(result["exit_code"], 0);
    assert_eq!(result["stdout"]["total_bytes"], 1_000_000);
    assert_eq!(result["stdout"]["truncated"], true);
    let retained = result["stdout"]["next_offset"].as_u64().unwrap();
    assert!(retained < 1_000_000);
    assert_eq!(
        base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            result["stdout"]["base64"].as_str().unwrap()
        )
        .unwrap(),
        vec![0; retained as usize]
    );

    let started = client.exec(r#"printf '%s' "$$"; exec sleep 60"#, 0, 1);
    let timed_out = client.poll_until(&started["job_id"], |r| r["state"] != "running");
    assert_eq!(timed_out["state"], "timed_out");
    let pid: u32 = timed_out["stdout"]["text"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let check = client.exec(
        &format!("while kill -0 {pid} 2>/dev/null; do sleep 0.01; done"),
        3,
        4,
    );
    assert_eq!(check["exit_code"], 0);
}

#[test]
fn closing_stdio_terminates_running_exec_jobs() {
    let mut fixture = Fixture::new();
    let client = &mut fixture.client;
    let started = client.exec(r#"trap '' HUP; printf '%s' "$$"; exec sleep 60"#, 1, 30);
    assert_eq!(started["state"], "running");
    let pid: u32 = started["stdout"]["text"].as_str().unwrap().parse().unwrap();
    let pid_path = std::path::Path::new("/proc").join(pid.to_string());
    assert!(pid_path.exists());
    drop(client.input.take());
    let deadline = Instant::now() + Duration::from_secs(5);
    while client.child.try_wait().unwrap().is_none() || pid_path.exists() {
        assert!(
            Instant::now() < deadline,
            "server did not stop guest exec {pid}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
