use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use test_support::process::{CommandOutcome, run_bounded};

struct NativeVerification {
    evidence: PathBuf,
    binary: PathBuf,
    sequence: std::cell::Cell<usize>,
    cleaned: std::cell::Cell<bool>,
    // Only resources a journey registers here are removed by `cleanup`,
    // so a run never touches machines or networks it did not create.
    machines: std::cell::RefCell<Vec<String>>,
    networks: std::cell::RefCell<Vec<String>>,
}

impl NativeVerification {
    fn new(journey: &str, image: &str) -> Self {
        assert_eq!(std::env::consts::OS, "macos", "requires native macOS");
        assert_eq!(std::env::consts::ARCH, "aarch64", "requires Apple Silicon");
        let out = std::env::var_os("OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/artifact")
            });
        let binary = out.join("darwin-arm64/vmctl");
        assert!(binary.is_file(), "build the signed native artifact first");
        let evidence = tempfile::Builder::new()
            .prefix("clankerd-verification-")
            .tempdir_in("/tmp")
            .unwrap()
            .keep();
        eprintln!("verification evidence retained at {}", evidence.display());
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let metadata = |name: &str, args: &[&str]| {
            let outcome = run_bounded(
                Command::new("git").args(args).current_dir(&source),
                &evidence.join(name),
                Duration::from_secs(10),
            )
            .expect("record checkout metadata");
            assert!(
                matches!(outcome, CommandOutcome::Exited(status) if status.success()),
                "git metadata failed; evidence {}",
                evidence.display()
            );
            fs::read(evidence.join(format!("{name}.stdout"))).unwrap()
        };
        let revision = metadata("revision", &["rev-parse", "HEAD"]);
        let patch = metadata("patch", &["diff", "--binary", "HEAD"]);
        metadata("status", &["status", "--porcelain"]);
        fs::write(evidence.join("source.patch"), &patch).unwrap();
        fs::write(evidence.join("manifest.json"), serde_json::to_vec_pretty(&serde_json::json!({
            "journey": journey, "source_revision": String::from_utf8_lossy(&revision).trim(),
            "source_patch_sha256": Sha256::digest(&patch).iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
            "binary": binary, "binary_sha256": Sha256::digest(fs::read(&binary).unwrap()).iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
            "image": image
        })).unwrap()).unwrap();
        Self {
            cleaned: std::cell::Cell::new(false),
            evidence,
            binary,
            sequence: std::cell::Cell::new(0),
            machines: std::cell::RefCell::new(Vec::new()),
            networks: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn run(&self, args: &[&str]) -> Option<i32> {
        let sequence = self.sequence.get();
        self.sequence.set(sequence + 1);
        let prefix = self.evidence.join(format!("{sequence:03}"));
        if let Err(error) = fs::write(
            prefix.with_extension("command.json"),
            serde_json::to_vec(args).unwrap(),
        ) {
            eprintln!("cannot record {args:?}: {error}");
            return None;
        }
        let outcome = run_bounded(
            Command::new(&self.binary)
                .args(args)
                .env("CLANKERD_STATE_DIR", self.evidence.join("state"))
                .env("CLANKERD_RUNTIME_DIR", self.evidence.join("run"))
                .env_remove("CLANKERD_DEV_GUESTD")
                .env_remove("CLANKERD_VMSPAWN_DEV_LOCAL"),
            &prefix,
            Duration::from_secs(180),
        );
        let code = match &outcome {
            Ok(CommandOutcome::Exited(status)) => status.code(),
            _ => None,
        };
        let _ = fs::write(prefix.with_extension("result"), format!("{outcome:?}"));
        code
    }

    fn ok(&self, args: &[&str]) -> String {
        assert_eq!(
            self.run(args),
            Some(0),
            "{args:?} failed; evidence {}",
            self.evidence.display()
        );
        fs::read_to_string(
            self.evidence
                .join(format!("{:03}.stdout", self.sequence.get() - 1)),
        )
        .unwrap()
        .trim()
        .to_owned()
    }

    fn remember_machine(&self, name: &str) {
        let mut machines = self.machines.borrow_mut();
        if !machines.iter().any(|owned| owned == name) {
            machines.push(name.to_owned());
        }
    }

    fn remember_network(&self, name: &str) {
        let mut networks = self.networks.borrow_mut();
        if !networks.iter().any(|owned| owned == name) {
            networks.push(name.to_owned());
        }
    }

    fn forget_machine(&self, name: &str) {
        self.machines.borrow_mut().retain(|owned| owned != name);
    }

    fn cleanup(&self) -> bool {
        let machines = self.machines.borrow().clone();
        let networks = self.networks.borrow().clone();
        let mut success = true;
        // Machines first: a network in use refuses removal. Logs are
        // collected before removal, as before, but are best effort.
        for machine in &machines {
            self.run(&["machine", "logs", machine]);
            if self.run(&["machine", "rm", "-f", machine]) != Some(0) {
                success = false;
            }
        }
        for network in &networks {
            if self.run(&["network", "rm", network]) != Some(0) {
                success = false;
            }
        }
        self.cleaned.set(success);
        let _ = fs::write(
            self.evidence.join("cleanup.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "success": success, "machines": machines, "networks": networks
            }))
            .unwrap(),
        );
        if !success {
            let mut retry = String::from("cleanup required:\nexport CLANKERD_STATE_DIR=");
            retry.push_str(&shell_quote(&self.evidence.join("state")));
            retry.push_str("\nexport CLANKERD_RUNTIME_DIR=");
            retry.push_str(&shell_quote(&self.evidence.join("run")));
            for machine in &machines {
                retry.push_str(&format!(
                    "\n{} machine rm -f {machine}",
                    shell_quote(&self.binary)
                ));
            }
            for network in &networks {
                retry.push_str(&format!(
                    "\n{} network rm {network}",
                    shell_quote(&self.binary)
                ));
            }
            eprintln!("{retry}");
        }
        success
    }
}

fn shell_quote(path: &std::path::Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

impl Drop for NativeVerification {
    fn drop(&mut self) {
        if !self.cleaned.get() {
            self.cleanup();
        }
    }
}

fn inspect(native: &NativeVerification) -> serde_json::Value {
    inspect_named(native, "example")
}

fn inspect_named(native: &NativeVerification, name: &str) -> serde_json::Value {
    let output = native.ok(&["machine", "inspect", name]);
    let records: Vec<serde_json::Value> = serde_json::from_str(&output).unwrap();
    records.into_iter().next().unwrap_or_else(|| {
        panic!(
            "inspect {name:?} returned no record; evidence {}",
            native.evidence.display()
        )
    })
}

/// First addresses seen on `eth0`, timed from `started` (just before the
/// `machine run`/`start` that booted the machine). An IPv6 address of
/// interest is non-link-local: link-local alone proves the interface is
/// up, not that macOS assigned a routable subnet. Link-local arrival is
/// recorded separately for the report.
struct FirstAddresses {
    ipv4: Option<(std::time::Duration, String)>,
    ipv6: Option<(std::time::Duration, String)>,
    ipv6_link_local: Option<(std::time::Duration, String)>,
}

/// Poll `machine inspect` until both required families appear, or the
/// IPv4 address has been present for `ipv6_grace` (host-only, where no
/// helper-chosen IPv6 exists yet). `require_ipv6` waits for a
/// global/ULA IPv6 address; otherwise the grace bounds the wait.
fn wait_for_addresses(
    native: &NativeVerification,
    name: &str,
    started: std::time::Instant,
    timeout: std::time::Duration,
    require_ipv6: bool,
    ipv6_grace: std::time::Duration,
) -> FirstAddresses {
    let mut found = FirstAddresses {
        ipv4: None,
        ipv6: None,
        ipv6_link_local: None,
    };
    loop {
        let elapsed = started.elapsed();
        let record = inspect_named(native, name);
        if let Some(details) = record["network_status"]["address_details"].as_array() {
            for detail in details {
                if detail["interface"].as_str() != Some("eth0") {
                    continue;
                }
                let Some(text) = detail["address"].as_str() else {
                    continue;
                };
                let Ok(address) = text.parse::<std::net::IpAddr>() else {
                    continue;
                };
                let text = address.to_string();
                if address.is_ipv4()
                    && !address.is_loopback()
                    && !address.is_unspecified()
                    && found.ipv4.is_none()
                {
                    found.ipv4 = Some((elapsed, text.clone()));
                } else if let std::net::IpAddr::V6(address) = address {
                    if address.is_unicast_link_local() {
                        if found.ipv6_link_local.is_none() {
                            found.ipv6_link_local = Some((elapsed, text));
                        }
                    } else if !address.is_loopback()
                        && !address.is_unspecified()
                        && found.ipv6.is_none()
                    {
                        found.ipv6 = Some((elapsed, text));
                    }
                }
            }
        }
        // Done with both families, or (when IPv6 is not required) once
        // IPv4 has been present for the IPv6 grace period.
        let done = found.ipv4.is_some()
            && (found.ipv6.is_some()
                || (!require_ipv6
                    && found
                        .ipv4
                        .as_ref()
                        .is_some_and(|(at, _)| elapsed.saturating_sub(*at) >= ipv6_grace)));
        if done {
            break;
        }
        // The grace case ends via `done` above, so the timeout caps the
        // wait for IPv4 (and, when required, for IPv6) without cutting
        // the host-only IPv6 grace short.
        if elapsed >= timeout && (found.ipv4.is_none() || require_ipv6) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    found
}

const SLEEP_WORKLOAD: &str = r#"trap "exit 0" TERM; while :; do sleep 1 & wait $!; done"#;

/// Start a detached `sleep` workload and return the instant just before
/// `machine run`, so address polling times from boot, not from after it.
fn run_sleep_machine(
    native: &NativeVerification,
    name: &str,
    network: &str,
    image: &str,
) -> std::time::Instant {
    let started = std::time::Instant::now();
    native.ok(&[
        "machine",
        "run",
        "-d",
        "--name",
        name,
        "--network",
        network,
        "--entrypoint",
        "/bin/sh",
        image,
        "-c",
        SLEEP_WORKLOAD,
    ]);
    native.remember_machine(name);
    started
}

fn vmctl_command(native: &NativeVerification, args: &[&str]) -> Command {
    let mut command = Command::new(&native.binary);
    command
        .args(args)
        .env("CLANKERD_STATE_DIR", native.evidence.join("state"))
        .env("CLANKERD_RUNTIME_DIR", native.evidence.join("run"))
        .env_remove("CLANKERD_DEV_GUESTD")
        .env_remove("CLANKERD_VMSPAWN_DEV_LOCAL");
    command
}

fn spawn_sleep_machine(
    native: &NativeVerification,
    name: &str,
    network: &str,
    image: &str,
) -> std::process::Child {
    native.remember_machine(name);
    vmctl_command(
        native,
        &[
            "machine",
            "run",
            "-d",
            "--name",
            name,
            "--network",
            network,
            "--entrypoint",
            "/bin/sh",
            image,
            "-c",
            SLEEP_WORKLOAD,
        ],
    )
    .spawn()
    .unwrap_or_else(|error| panic!("starting {name} on {network}: {error}"))
}

fn wait_success(mut child: std::process::Child, what: &str) {
    let status = child
        .wait()
        .unwrap_or_else(|error| panic!("{what}: {error}"));
    assert!(status.success(), "{what} failed: {status}");
}

fn network_subnets(native: &NativeVerification, name: &str) -> serde_json::Value {
    let output = native.ok(&["network", "inspect", name]);
    serde_json::from_str::<Vec<serde_json::Value>>(&output)
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

fn routable_subnet(record: &serde_json::Value, family: &str) -> Option<String> {
    record[family]["subnets"]
        .as_array()?
        .iter()
        .find_map(|subnet| {
            let address = subnet["address"].as_str()?;
            (!address.starts_with("fe80:")).then(|| address.to_owned())
        })
}

// Stop only: `cleanup` is the sole remover (logs, then `machine rm -f`
// for each registered machine, then each registered network), so a
// second removal here would make cleanup report a missing resource.
fn stop_machine(native: &NativeVerification, name: &str) {
    native.ok(&["machine", "stop", "-t", "15", name]);
}

fn addr_line_interface(line: &str) -> Option<&str> {
    line.split_whitespace()
        .nth(1)
        .map(|iface| iface.trim_end_matches(':'))
}

fn format_first(found: &Option<(std::time::Duration, String)>) -> String {
    found
        .as_ref()
        .map(|(elapsed, address)| format!("{:.3}s {address}", elapsed.as_secs_f64()))
        .unwrap_or_else(|| "none".into())
}

#[test]
#[ignore = "requires signed Apple Silicon artifact and registry access"]
fn lifecycle_preserves_machine_after_workload_exit_and_disk_across_boots() {
    let image = std::env::var("IMAGE").unwrap_or_else(|_| "ghcr.io/monai/clankers:slim".into());
    let native = NativeVerification::new("lifecycle", &image);
    native.ok(&["--version"]);
    let workload = r#"
        test "$$" = 1
        if [ ! -f /tmp/verification-value ]; then
            printf example > /tmp/verification-value
        fi
        if [ -f /tmp/verification-ignore-stop ]; then
            trap '' USR1
        else
            trap 'echo graceful-stop; exit 0' USR1
        fi
        echo "workload-pid=$$"
        touch /run/verification-ready
        while [ ! -f /run/verification-exit ]; do sleep 0.1; done
        echo workload-exiting
        exit 23
    "#;
    let ready = "while [ ! -f /run/verification-ready ]; do sleep 0.1; done";
    native.ok(&[
        "machine",
        "run",
        "-d",
        "--name",
        "example",
        "--stop-signal",
        "USR1",
        "--user",
        "0",
        "--entrypoint",
        "/bin/sh",
        &image,
        "-ec",
        workload,
    ]);
    native.remember_machine("example");
    native.ok(&[
        "machine", "exec", "example", "sh", "-ec",
        &format!(
            r#"{ready}; test "$(cat /proc/1/comm)" = sh; ! grep -hqsx clankerd-guestd /proc/[0-9]*/comm"#
        ),
    ]);
    assert_eq!(inspect(&native)["workload"]["status"], "running");
    assert_eq!(
        native.run(&[
            "machine",
            "exec",
            "example",
            "sh",
            "-ec",
            "echo exec-session-open; touch /run/verification-exit; while :; do sleep 1; done",
        ]),
        Some(137),
        "workload exit kills the open exec session"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let state = loop {
        let state = inspect(&native);
        if state["workload"]["status"] == "exited" {
            break state;
        }
        assert!(std::time::Instant::now() < deadline, "{state}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(state["state"]["status"], "running");
    assert_eq!(state["workload"]["exit_code"], 23);
    assert_eq!(
        native.run(&["machine", "exec", "example", "sh", "-c", "exit 0"]),
        Some(1)
    );
    let logs = native.ok(&["machine", "logs", "example"]);
    assert!(logs.contains("workload-pid=1"));
    assert!(logs.contains("workload-exiting"));

    native.ok(&["machine", "stop", "example"]);
    native.ok(&["machine", "start", "example"]);
    assert_eq!(
        native.ok(&[
            "machine", "exec", "example", "sh", "-ec",
            &format!(
                "{ready}; test ! -e /run/verification-exit; \n                 touch /tmp/verification-ignore-stop; cat /tmp/verification-value"
            ),
        ]),
        "example"
    );
    assert_eq!(inspect(&native)["workload"]["status"], "running");
    native.ok(&["machine", "stop", "-t", "15", "example"]);
    assert_eq!(inspect(&native)["workload"]["exit_code"], 0);
    assert!(
        native
            .ok(&["machine", "logs", "example"])
            .contains("graceful-stop")
    );

    native.ok(&["machine", "start", "example"]);
    native.ok(&["machine", "exec", "example", "sh", "-ec", ready]);
    native.ok(&["machine", "stop", "-t", "1", "example"]);
    let state = inspect(&native);
    assert_eq!(state["state"]["status"], "exited");
    assert_eq!(state["state"]["exit_code"], 137);
    assert!(native.cleanup(), "owned machine removal succeeds");
}

#[test]
#[ignore = "requires signed Apple Silicon artifact, DIND_IMAGE and DIND_INNER_IMAGE_ARCHIVE"]
fn foreground_dockerd_runs_as_workload_pid_one_and_stops_cleanly() {
    let image = std::env::var("DIND_IMAGE").expect("set DIND_IMAGE to the built images/dind image");
    let archive = std::env::var_os("DIND_INNER_IMAGE_ARCHIVE")
        .expect("set DIND_INNER_IMAGE_ARCHIVE to a docker save archive of hello-world:latest");
    let native = NativeVerification::new("foreground-dockerd", &image);
    let fixture = native.evidence.join("inner-image");
    fs::create_dir(&fixture).unwrap();
    fs::copy(archive, fixture.join("hello-world.tar")).unwrap();
    let mount = format!("{}:/verification-images:ro", fixture.display());
    let registry = std::env::var("DIND_INSECURE_REGISTRY").ok();
    let mut run = Vec::new();
    if let Some(registry) = &registry {
        run.extend(["--insecure-registry", registry.as_str()]);
    }
    run.extend([
        "machine",
        "run",
        "-d",
        "--name",
        "example",
        "--memory",
        "2G",
        "--volume",
        &mount,
        "--entrypoint",
        "dockerd",
        &image,
        "--host=unix:///var/run/docker.sock",
        "--data-root=/storage/docker",
        "--firewall-backend=nftables",
    ]);
    native.ok(&run);
    native.remember_machine("example");
    native.ok(&[
        "machine",
        "exec",
        "example",
        "sh",
        "-ec",
        r#"test "$(cat /proc/1/comm)" = dockerd
           for attempt in $(seq 60); do docker info && exit 0; sleep 1; done
           exit 1"#,
    ]);
    native.ok(&[
        "machine",
        "exec",
        "example",
        "docker",
        "load",
        "-i",
        "/verification-images/hello-world.tar",
    ]);
    assert!(
        native
            .ok(&[
                "machine",
                "exec",
                "example",
                "docker",
                "run",
                "--rm",
                "--pull=never",
                "hello-world"
            ])
            .contains("Hello from Docker!")
    );
    native.ok(&["machine", "stop", "-t", "30", "example"]);
    let state = inspect(&native);
    assert_eq!(state["state"]["status"], "exited");
    assert_eq!(state["workload"]["exit_code"], 0);
    assert!(native.cleanup(), "owned machine removal succeeds");
}

#[test]
#[ignore = "requires signed Apple Silicon artifact, network helper and registry access"]
fn networking_check_reports_address_timing_reuse_and_idle_silence() {
    // One Mac-only journey: boot/exec without addresses, address timing
    // on shared and host-only, IPv4 reuse across a restart, and an idle
    // machine making no outside connection. Linux cannot show any of
    // these (local guest skips network setup); on Linux the CMake target
    // fails with a reason instead of running this test.
    let image = std::env::var("IMAGE").unwrap_or_else(|_| "ghcr.io/monai/clankers:slim".into());
    let native = NativeVerification::new("networking", &image);
    native.ok(&["--version"]);
    native.ok(&["network", "create", "--mode", "shared", "net-shared"]);
    native.remember_network("net-shared");
    // (8) Stopping and at once starting the only machine of a network
    // succeeds and keeps its subnets: the helper picks them once,
    // the attach saves them, and the next start sends them back.
    native.ok(&["network", "create", "--mode", "shared", "net-restart"]);
    native.remember_network("net-restart");
    // Automatic subnets are unknown until the first start.
    let before = network_subnets(&native, "net-restart");
    assert_eq!(before["ipv4"]["subnets"], serde_json::json!([]));
    assert_eq!(before["ipv6"]["subnets"], serde_json::json!([]));
    run_sleep_machine(&native, "net-restart-check", "net-restart", &image);
    // The attach saved the helper's subnets even before any later
    // failure could occur; stopping and at once starting keeps them.
    let picked = network_subnets(&native, "net-restart");
    assert!(picked["ipv4"]["subnets"][0]["address"].is_string());
    assert!(picked["ipv6"]["subnets"].is_array());
    native.ok(&["machine", "stop", "-t", "15", "net-restart-check"]);
    native.ok(&["machine", "start", "net-restart-check"]);
    let after = network_subnets(&native, "net-restart");
    assert_eq!(after["ipv4"], picked["ipv4"]);
    assert_eq!(after["ipv6"], picked["ipv6"]);
    eprintln!(
        "networking restart: only machine stopped and at once started; subnets kept ({})",
        picked["ipv4"]
    );
    stop_machine(&native, "net-restart-check");

    let connection = r#"timeout 5 bash -c "exec 3<>/dev/tcp/1.1.1.1/443""#;
    // `none`: `matches!(code, Some(code) if code != 0)` for the
    // 1.1.1.1:443 connection, every `ip -o addr` address line on
    // `lo`, and `native.ok` for `true` and `machine logs`. The
    // connection and address assertions fail if libkrun's implicit
    // vsock socket passing is still on, which gives a `--network
    // none` machine the host's network; `true` and logs fail if
    // exec or logs need a network address.
    run_sleep_machine(&native, "net-none-check", "none", &image);
    let code = native.run(&["machine", "exec", "net-none-check", "sh", "-ec", connection]);
    assert!(
        matches!(code, Some(code) if code != 0),
        "networking none: expected the connection to 1.1.1.1:443 to fail, got {code:?}"
    );
    let addresses = native.ok(&[
        "machine",
        "exec",
        "net-none-check",
        "sh",
        "-ec",
        "ip -o addr",
    ]);
    let address_lines: Vec<&str> = addresses
        .lines()
        .filter(|line| line.contains(" inet ") || line.contains(" inet6 "))
        .collect();
    assert!(
        !address_lines.is_empty(),
        "networking none: `ip -o addr` reported no addresses: {addresses}"
    );
    assert!(
        address_lines
            .iter()
            .all(|line| addr_line_interface(line) == Some("lo")),
        "networking none: expected only loopback addresses, got: {addresses}"
    );
    native.ok(&["machine", "exec", "net-none-check", "sh", "-ec", "true"]);
    native.ok(&["machine", "logs", "net-none-check"]);
    eprintln!("networking none: connection failed, only loopback addresses, true and logs ok");
    stop_machine(&native, "net-none-check");
    // `starts`: `native.ok(&["machine", "start", name])` on each of 20
    // restarts of one `none` machine. A failed start would show a
    // `none` machine not coming back after a stop, e.g. a guest event
    // sent before the guest closed being dropped instead of read.
    run_sleep_machine(&native, "net-starts-check", "none", &image);
    for _ in 0..20 {
        stop_machine(&native, "net-starts-check");
        native.ok(&["machine", "start", "net-starts-check"]);
    }
    stop_machine(&native, "net-starts-check");
    eprintln!("networking starts: one none machine started and stopped 20 times");
    // `parallel`: both child `machine run` processes succeed and
    // `assert_ne!(first_ipv4, second_ipv4)` /
    // `assert_ne!(first_ipv6, second_ipv6)`. Networks started together
    // getting the same subnet would show the helper recording a subnet
    // only after macOS started the network, instead of reserving it
    // before.
    for round in 0..5 {
        let a_network = format!("net-parallel-{round}-a");
        let b_network = format!("net-parallel-{round}-b");
        native.ok(&["network", "create", "--mode", "shared", &a_network]);
        native.remember_network(&a_network);
        native.ok(&["network", "create", "--mode", "shared", &b_network]);
        native.remember_network(&b_network);
        let a_machine = format!("net-parallel-{round}-a-check");
        let b_machine = format!("net-parallel-{round}-b-check");
        let a_child = spawn_sleep_machine(&native, &a_machine, &a_network, &image);
        let b_child = spawn_sleep_machine(&native, &b_machine, &b_network, &image);
        wait_success(
            a_child,
            &format!("networking parallel round {round}: start {a_machine}"),
        );
        wait_success(
            b_child,
            &format!("networking parallel round {round}: start {b_machine}"),
        );
        let first = network_subnets(&native, &a_network);
        let second = network_subnets(&native, &b_network);
        let first_ipv4 = routable_subnet(&first, "ipv4");
        let second_ipv4 = routable_subnet(&second, "ipv4");
        let first_ipv6 = routable_subnet(&first, "ipv6");
        let second_ipv6 = routable_subnet(&second, "ipv6");
        assert!(
            first_ipv4.is_some() && second_ipv4.is_some(),
            "networking parallel round {round}: expected IPv4 subnets: {first} {second}"
        );
        assert_ne!(
            first_ipv4, second_ipv4,
            "networking parallel round {round}: IPv4 subnets must differ: {first} {second}"
        );
        assert!(
            first_ipv6.is_some() && second_ipv6.is_some(),
            "networking parallel round {round}: expected IPv6 subnets: {first} {second}"
        );
        assert_ne!(
            first_ipv6, second_ipv6,
            "networking parallel round {round}: IPv6 subnets must differ: {first} {second}"
        );
        eprintln!(
            "networking parallel: round {round} ipv4={first_ipv4:?}/{second_ipv4:?} ipv6={first_ipv6:?}/{second_ipv6:?} differ"
        );
        stop_machine(&native, &a_machine);
        stop_machine(&native, &b_machine);
    }
    // `replaced`: `native.ok(&["machine", "start", name])` for A again
    // and `assert_ne!(new_ipv6, Some(old_ipv6))`. Restarting A with
    // the same IPv6 would show the library refusing the helper's
    // replacement of a taken automatic IPv6 subnet.
    native.ok(&["network", "create", "--mode", "shared", "net-replaced-a"]);
    native.remember_network("net-replaced-a");
    run_sleep_machine(&native, "net-replaced-a-check", "net-replaced-a", &image);
    let old_record = network_subnets(&native, "net-replaced-a");
    let old_ipv6 = routable_subnet(&old_record, "ipv6").unwrap_or_else(|| {
        panic!("networking replaced: expected an IPv6 subnet for A: {old_record}")
    });
    stop_machine(&native, "net-replaced-a-check");
    native.ok(&[
        "network",
        "create",
        "--mode",
        "shared",
        "--subnet",
        &format!("{old_ipv6}/64"),
        "net-replaced-b",
    ]);
    native.remember_network("net-replaced-b");
    run_sleep_machine(&native, "net-replaced-b-check", "net-replaced-b", &image);
    native.ok(&["machine", "start", "net-replaced-a-check"]);
    let new_record = network_subnets(&native, "net-replaced-a");
    let new_ipv6 = routable_subnet(&new_record, "ipv6");
    assert!(
        new_ipv6.is_some(),
        "networking replaced: expected a new IPv6 subnet for A: {new_record}"
    );
    assert_ne!(
        new_ipv6,
        Some(old_ipv6.clone()),
        "networking replaced: A kept IPv6 subnet {old_ipv6} taken by B: {new_record}"
    );
    eprintln!("networking replaced: A ipv6 {old_ipv6} replaced by {new_ipv6:?} after B took it");
    stop_machine(&native, "net-replaced-b-check");
    stop_machine(&native, "net-replaced-a-check");
    // `stop-both`: both parallel `machine stop` children succeed and
    // `native.ok(&["machine", "start", name])` for one machine at once.
    // A failed start would show the network freed after the first
    // stop while the second machine was still being removed.
    native.ok(&[
        "network",
        "create",
        "--mode",
        "shared",
        "--subnet",
        "172.16.26.0/24",
        "--subnet",
        "fd26::/64",
        "net-stop-both",
    ]);
    native.remember_network("net-stop-both");
    for round in 0..8 {
        let a = format!("net-stop-both-{round}-a");
        let b = format!("net-stop-both-{round}-b");
        run_sleep_machine(&native, &a, "net-stop-both", &image);
        run_sleep_machine(&native, &b, "net-stop-both", &image);
        let a_stop = vmctl_command(&native, &["machine", "stop", "-t", "15", &a])
            .spawn()
            .unwrap_or_else(|error| {
                panic!("networking stop-both round {round}: stopping {a}: {error}")
            });
        let b_stop = vmctl_command(&native, &["machine", "stop", "-t", "15", &b])
            .spawn()
            .unwrap_or_else(|error| {
                panic!("networking stop-both round {round}: stopping {b}: {error}")
            });
        wait_success(
            a_stop,
            &format!("networking stop-both round {round}: stop {a}"),
        );
        wait_success(
            b_stop,
            &format!("networking stop-both round {round}: stop {b}"),
        );
        native.ok(&["machine", "start", &a]);
        stop_machine(&native, &a);
        eprintln!("networking stop-both: round {round} both stopped, one started and stopped");
    }
    native.ok(&["network", "create", "--mode", "host-only", "net-hostonly"]);
    native.remember_network("net-hostonly");

    // (1) Dead network. Fixture, defined explicitly: there is no CLI seam
    // for a permanently unanswered DHCP server at this base, so "dead"
    // means start returns and exec succeeds immediately, with no wait
    // for any address. That is the boot-without-waiting guarantee; an address may
    // already have arrived by the time exec runs, which does not weaken
    // the check that boot/exec were not gated on it.
    run_sleep_machine(&native, "net-dead", "net-shared", &image);
    assert_eq!(
        native.ok(&[
            "machine",
            "exec",
            "net-dead",
            "sh",
            "-ec",
            "echo dead-exec-ok"
        ]),
        "dead-exec-ok",
        "expected immediate exec on a machine whose addresses may not have arrived yet"
    );
    assert_eq!(
        inspect_named(&native, "net-dead")["workload"]["status"],
        "running"
    );
    eprintln!(
        "networking dead: exec succeeded immediately after start, without waiting for an address"
    );
    stop_machine(&native, "net-dead");

    // (2) Shared timing: time from just before `machine run` to the first
    // IPv4 and first non-link-local IPv6 in `address_details`.
    let started = run_sleep_machine(&native, "net-shared-check", "net-shared", &image);
    let shared = wait_for_addresses(
        &native,
        "net-shared-check",
        started,
        Duration::from_secs(60),
        true,
        Duration::ZERO,
    );
    assert!(
        shared.ipv4.is_some(),
        "shared: expected an IPv4 address within 60s of boot, got ipv4={} ipv6={} ipv6-link-local={}",
        format_first(&shared.ipv4),
        format_first(&shared.ipv6),
        format_first(&shared.ipv6_link_local)
    );
    assert!(
        shared.ipv6.is_some(),
        "shared: expected a non-link-local IPv6 address within 60s of boot, got ipv4={} ipv6={} ipv6-link-local={}",
        format_first(&shared.ipv4),
        format_first(&shared.ipv6),
        format_first(&shared.ipv6_link_local)
    );
    eprintln!(
        "networking shared: ipv4 {} ; ipv6 {} ; ipv6-link-local {}",
        format_first(&shared.ipv4),
        format_first(&shared.ipv6),
        format_first(&shared.ipv6_link_local)
    );
    let first_ipv4 = shared.ipv4.unwrap().1;

    // (3) IPv4 reuse: stop, restart, wait for IPv4 again, report whether
    // it is the address released by the stop. Reported, not asserted:
    // macOS may hold a released address (see spec, Known limits).
    native.ok(&["machine", "stop", "-t", "15", "net-shared-check"]);
    let restarted = std::time::Instant::now();
    native.ok(&["machine", "start", "net-shared-check"]);
    let after = wait_for_addresses(
        &native,
        "net-shared-check",
        restarted,
        Duration::from_secs(60),
        false,
        Duration::ZERO,
    );
    assert!(
        after.ipv4.is_some(),
        "shared restart: expected an IPv4 address within 60s of restart, got ipv4={}",
        format_first(&after.ipv4)
    );
    let second_ipv4 = after.ipv4.unwrap().1;
    eprintln!(
        "networking reuse: ipv4 before={first_ipv4} after={second_ipv4} reused={}",
        first_ipv4 == second_ipv4
    );

    // (4) Idle / no outside connection. Seam: guest /proc/net/tcp{,6}
    // after 5s idle, asserting no ESTABLISHED (state 01) socket with a
    // non-loopback, non-unspecified remote. The workload is only
    // `sleep`, so any such socket would be Clankerd's own. This is
    // indirect proof: it covers persistent TCP, not UDP/DHCP or ICMP.
    native.ok(&[
        "machine",
        "exec",
        "net-shared-check",
        "sh",
        "-ec",
        r#"sleep 5
           awk 'FNR>1 && $4=="01" && $3!="0100007F" && $3!="00000000" && $3!="00000000000000000000000000000001" && $3!="00000000000000000000000000000000" {print FILENAME": local="$2" remote="$3; bad=1} END {exit bad}' /proc/net/tcp /proc/net/tcp6"#,
    ]);
    eprintln!(
        "networking idle: no non-loopback ESTABLISHED TCP socket after 5s idle (/proc/net/tcp{{,6}})"
    );
    // `traffic`: `native.ok` for the 1.1.1.1:443 connection and for
    // `getent ahosts example.com` on `net-shared-check`. A failure
    // would show the shared machine with no outside connection or
    // DNS, or that the connection command itself cannot succeed.
    native.ok(&[
        "machine",
        "exec",
        "net-shared-check",
        "sh",
        "-ec",
        connection,
    ]);
    let hosts = native.ok(&[
        "machine",
        "exec",
        "net-shared-check",
        "sh",
        "-ec",
        "getent ahosts example.com",
    ]);
    assert!(
        !hosts.is_empty(),
        "networking traffic: `getent ahosts example.com` returned no addresses"
    );
    eprintln!("networking traffic: connection to 1.1.1.1:443 and DNS for example.com succeeded");
    // No assertion: whether an IPv4 address comes back after a flush
    // on a shared machine is reported, not required.
    native.ok(&[
        "machine",
        "exec",
        "--user",
        "0",
        "net-shared-check",
        "sh",
        "-ec",
        "ip -4 addr flush dev eth0",
    ]);
    std::thread::sleep(Duration::from_secs(10));
    let flushed = native.ok(&[
        "machine",
        "exec",
        "net-shared-check",
        "sh",
        "-ec",
        "ip -o -4 addr show dev eth0",
    ]);
    let ipv4_back = flushed
        .lines()
        .any(|line| line.contains(" inet ") && addr_line_interface(line) == Some("eth0"));
    eprintln!("networking flush-dev-eth0: ipv4 address back after flush: {ipv4_back}");
    stop_machine(&native, "net-shared-check");

    // (2) Host-only timing. IPv4 is required; a non-link-local IPv6
    // address is given a 10s grace after IPv4 and then reported as a
    // skip, not a failure: host-only networks have no helper-chosen
    // IPv6 yet, so only link-local may appear.
    let started = run_sleep_machine(&native, "net-host-check", "net-hostonly", &image);
    let host_only = wait_for_addresses(
        &native,
        "net-host-check",
        started,
        Duration::from_secs(60),
        false,
        Duration::from_secs(10),
    );
    assert!(
        host_only.ipv4.is_some(),
        "host-only: expected an IPv4 address within 60s of boot, got ipv4={} ipv6={} ipv6-link-local={}",
        format_first(&host_only.ipv4),
        format_first(&host_only.ipv6),
        format_first(&host_only.ipv6_link_local)
    );
    if host_only.ipv6.is_some() {
        eprintln!(
            "networking host-only: ipv4 {} ; ipv6 {}",
            format_first(&host_only.ipv4),
            format_first(&host_only.ipv6)
        );
    } else {
        eprintln!(
            "networking host-only: ipv4 {} ; ipv6 skip: no non-link-local IPv6 within 10s after IPv4 (link-local {}) — no helper-chosen IPv6 yet",
            format_first(&host_only.ipv4),
            format_first(&host_only.ipv6_link_local)
        );
    }
    stop_machine(&native, "net-host-check");
    // `release`: `assert!(found.ipv4.is_some(), ...)` for each of
    // seven machines on a /29, in turn. A machine without an address
    // would show addresses not freed when a machine stops and is
    // removed.
    native.ok(&[
        "network",
        "create",
        "--mode",
        "shared",
        "--subnet",
        "172.16.27.0/29",
        "net-release",
    ]);
    native.remember_network("net-release");
    for round in 0..7 {
        let name = format!("net-release-{round}");
        let started = run_sleep_machine(&native, &name, "net-release", &image);
        let found = wait_for_addresses(
            &native,
            &name,
            started,
            Duration::from_secs(60),
            false,
            Duration::ZERO,
        );
        assert!(
            found.ipv4.is_some(),
            "networking release round {round}: expected an IPv4 address within 60s, got ipv4={}",
            format_first(&found.ipv4)
        );
        stop_machine(&native, &name);
        native.ok(&["machine", "rm", "-f", &name]);
        native.forget_machine(&name);
    }
    eprintln!("networking release: seven machines on a /29 each got an IPv4 address");

    assert!(
        native.cleanup(),
        "owned machines and networks removal succeeds"
    );
}
