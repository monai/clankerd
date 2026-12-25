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
/// helper-chosen IPv6 exists yet: ticket 13). `require_ipv6` waits for a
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
        "exec sleep 3600",
    ]);
    native.remember_machine(name);
    started
}

// Stop only: `cleanup` is the sole remover (logs, then `machine rm -f`
// for each registered machine, then each registered network), so a
// second removal here would make cleanup report a missing resource.
fn stop_machine(native: &NativeVerification, name: &str) {
    native.ok(&["machine", "stop", "-t", "15", name]);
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
    let network_subnets = |name: &str| -> serde_json::Value {
        let output = native.ok(&["network", "inspect", name]);
        serde_json::from_str::<Vec<serde_json::Value>>(&output)
            .unwrap()
            .into_iter()
            .next()
            .unwrap()
    };
    // Automatic subnets are unknown until the first start.
    let before = network_subnets("net-restart");
    assert_eq!(before["ipv4"]["subnets"], serde_json::json!([]));
    assert_eq!(before["ipv6"]["subnets"], serde_json::json!([]));
    run_sleep_machine(&native, "net-restart-check", "net-restart", &image);
    // The attach saved the helper's subnets even before any later
    // failure could occur; stopping and at once starting keeps them.
    let picked = network_subnets("net-restart");
    assert!(picked["ipv4"]["subnets"][0]["address"].is_string());
    assert!(picked["ipv6"]["subnets"].is_array());
    native.ok(&["machine", "stop", "-t", "15", "net-restart-check"]);
    native.ok(&["machine", "start", "net-restart-check"]);
    let after = network_subnets("net-restart");
    assert_eq!(after["ipv4"], picked["ipv4"]);
    assert_eq!(after["ipv6"], picked["ipv6"]);
    eprintln!(
        "networking restart: only machine stopped and at once started; subnets kept ({})",
        picked["ipv4"]
    );
    stop_machine(&native, "net-restart-check");

    // (6) A new network avoids a subnet another network already uses,
    // in each family. The first network stays running, so the helper
    // table holds its subnets while the second starts; comparing two
    // live networks needs no assumption that e.g. 192.168.231.0/24 is
    // free on this Mac.
    for name in ["net-avoid-first", "net-avoid-second"] {
        native.ok(&["network", "create", "--mode", "shared", name]);
        native.remember_network(name);
    }
    run_sleep_machine(&native, "net-avoid-first-check", "net-avoid-first", &image);
    run_sleep_machine(
        &native,
        "net-avoid-second-check",
        "net-avoid-second",
        &image,
    );
    let routable = |record: &serde_json::Value, family: &str| {
        record[family]["subnets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|subnet| !subnet["address"].as_str().unwrap().starts_with("fe80:"))
            .map(|subnet| subnet["address"].as_str().unwrap().to_owned())
    };
    let first = network_subnets("net-avoid-first");
    let second = network_subnets("net-avoid-second");
    let first_ipv4 = routable(&first, "ipv4");
    let second_ipv4 = routable(&second, "ipv4");
    let first_ipv6 = routable(&first, "ipv6");
    let second_ipv6 = routable(&second, "ipv6");
    assert!(
        first_ipv4.is_some() && second_ipv4.is_some(),
        "{first} {second}"
    );
    assert_ne!(
        first_ipv4, second_ipv4,
        "IPv4 subnets must differ: {first} {second}"
    );
    assert!(
        first_ipv6.is_some() && second_ipv6.is_some(),
        "{first} {second}"
    );
    assert_ne!(
        first_ipv6, second_ipv6,
        "IPv6 subnets must differ: {first} {second}"
    );
    eprintln!(
        "networking avoid: first ipv4={first_ipv4:?} ipv6={first_ipv6:?}; second ipv4={second_ipv4:?} ipv6={second_ipv6:?}"
    );
    stop_machine(&native, "net-avoid-first-check");
    stop_machine(&native, "net-avoid-second-check");
    native.ok(&["network", "create", "--mode", "host-only", "net-hostonly"]);
    native.remember_network("net-hostonly");

    // (1) Dead network. Fixture, defined explicitly: there is no CLI seam
    // for a permanently unanswered DHCP server at this base, so "dead"
    // means start returns and exec succeeds immediately, with no wait
    // for any address. That is what ticket 05 guarantees; an address may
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
    // (5) Omitted IPv6 subnet: no CLI/inspect seam distinguishes macOS
    // omitting the subnet from reporting it (ticket 03 logs it inside
    // the helper daemon only). Report "unknown" rather than claiming
    // the omitted case was exercised.
    eprintln!(
        "networking shared: ipv4 {} ; ipv6 {} ; ipv6-link-local {} ; ipv6-omitted-subnet: unknown (IPv6 works; no inspect seam distinguishes macOS omitting the subnet from reporting it)",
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
    stop_machine(&native, "net-shared-check");

    // (2) Host-only timing. IPv4 is required; a non-link-local IPv6
    // address is given a 10s grace after IPv4 and then reported as a
    // skip, not a failure: host-only networks have no helper-chosen
    // IPv6 yet (ticket 13), so only link-local may appear.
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
            "networking host-only: ipv4 {} ; ipv6 skip: no non-link-local IPv6 within 10s after IPv4 (link-local {}) — no helper-chosen IPv6 yet (ticket 13)",
            format_first(&host_only.ipv4),
            format_first(&host_only.ipv6_link_local)
        );
    }
    stop_machine(&native, "net-host-check");

    assert!(
        native.cleanup(),
        "owned machines and networks removal succeeds"
    );
}
