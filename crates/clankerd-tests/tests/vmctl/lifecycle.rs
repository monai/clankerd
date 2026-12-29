//! CLI: the `run` flags that shape the workload, and a guest management
//! environment that is missing. guestd is a local process.

use crate::registry;

use super::common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{guestd, text, vmctl};

struct Cli {
    dir: tempfile::TempDir,
    guestd: PathBuf,
}

impl Drop for Cli {
    fn drop(&mut self) {
        drop(common::cleanup_on_drop(self.dir.path(), &self.guestd));
    }
}

impl Cli {
    fn new() -> Self {
        Cli {
            dir: tempfile::Builder::new().prefix("vm").tempdir().unwrap(),
            guestd: guestd(),
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        vmctl(self.root(), &self.guestd, args)
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }
}

#[test]
fn with_the_libkrun_backend_run_pulls_the_image_and_needs_the_guest_boot_directory() {
    let cli = Cli::new();
    let reg = registry::Registry::start();
    reg.push("test/app", "v1", &[registry::layer(&[("hello", b"hi")])]);
    let boot = cli.root().join("linux-arm64");
    std::fs::create_dir(&boot).unwrap();
    std::fs::copy(&cli.guestd, boot.join("clankerd-guestd")).unwrap();
    let out = Command::new(test_support::prebuilt_binary("vmctl"))
        .args(["run", &format!("{}/test/app:v1", reg.addr), "true"])
        .env("CLANKERD_STATE_DIR", cli.root().join("state"))
        .env("CLANKERD_RUNTIME_DIR", cli.root().join("run"))
        .env("CLANKERD_CACHE_DIR", cli.root().join("cache"))
        .env("CLANKERD_INSECURE_REGISTRIES", &reg.addr)
        .env(
            "CLANKERD_INTERNAL_HYPERVISOR_VMSPAWN",
            "/no/such/clankerd-vmspawn",
        )
        .env(
            "CLANKERD_INTERNAL_HYPERVISOR_GUEST_MANAGEMENT_ENVIRONMENT",
            &boot,
        )
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = text(&out.stderr);
    assert!(
        err.contains("guest management environment")
            && err.contains("mise exec -- cmake --build --preset default --target build"),
        "{err}"
    );
    let cached = std::fs::read_dir(cli.root().join("cache/images"))
        .unwrap()
        .count();
    assert_eq!(cached, 1, "the image should be in the cache");
}

#[test]
fn entrypoint_env_user_and_workdir_flags_shape_the_workload() {
    let cli = Cli::new();
    let out = cli.root().join("out");
    let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
    let user = format!("{uid}:{gid}");
    let script = format!("echo \"$GREETING $PWD $(id -u)\" > {}", out.display());
    let run = cli.run(&[
        "run",
        "-e",
        "GREETING=first",
        "-e",
        "GREETING=hello",
        "-u",
        &user,
        "-w",
        "/tmp",
        "--entrypoint",
        "/bin/sh",
        "img",
        "-c",
        &script,
    ]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        format!("hello /tmp {uid}\n")
    );
}
