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
                .env_remove("CLANKERD_VMSPAWN_DEV_LOCAL")
                .env_remove("CLANKERD_BOOT_DIR_ROOT"),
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

    fn cleanup(&self) -> bool {
        self.run(&["machine", "logs", "example"]);
        let success = self.run(&["machine", "rm", "-f", "example"]) == Some(0);
        self.cleaned.set(success);
        let _ = fs::write(
            self.evidence.join("cleanup.json"),
            format!("{{\"success\":{success}}}"),
        );
        if !success {
            eprintln!(
                "cleanup required:\nexport CLANKERD_STATE_DIR={}\nexport CLANKERD_RUNTIME_DIR={}\n{} machine rm -f example",
                shell_quote(&self.evidence.join("state")),
                shell_quote(&self.evidence.join("run")),
                shell_quote(&self.binary)
            );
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
    let output = native.ok(&["machine", "inspect", "example"]);
    let records: Vec<serde_json::Value> = serde_json::from_str(&output).unwrap();
    records.into_iter().next().unwrap()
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
