//! Helpers shared by the CLI tests: the local guestd, vmctl invocations
//! over a temp state directory, and polling.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

pub fn guestd() -> PathBuf {
    test_support::prebuilt_binary("clankerd-guestd")
}

/// Built once: a test runs many commands.
pub fn vmspawn() -> PathBuf {
    static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| test_support::prebuilt_binary("clankerd-vmspawn"))
        .clone()
}

/// `vmctl args...` over the state in `dir`, with guestd as a local process.
pub fn command(dir: &Path, guestd: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(test_support::prebuilt_binary("vmctl"));
    c.args(args)
        .env("CLANKERD_STATE_DIR", dir.join("state"))
        .env("CLANKERD_RUNTIME_DIR", dir.join("run"))
        .env("CLANKERD_INTERNAL_HYPERVISOR_GUESTD", guestd)
        .env("CLANKERD_INTERNAL_HYPERVISOR_VMSPAWN", vmspawn());
    c
}

pub fn vmctl(dir: &Path, guestd: &Path, args: &[&str]) -> Output {
    command(dir, guestd, args).output().unwrap()
}

pub fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Polls `ok` every 20 ms for up to 10 s.
pub fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Removes persistent machines while their test state directory still exists.
pub struct Cleanup {
    dir: PathBuf,
    guestd: PathBuf,
}

pub fn cleanup_on_drop(dir: &Path, guestd: &Path) -> Cleanup {
    Cleanup {
        dir: dir.to_owned(),
        guestd: guestd.to_owned(),
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let Ok(entries) = std::fs::read_dir(self.dir.join("state/machines")) else {
            return;
        };
        for entry in entries.flatten() {
            if let Some(id) = entry.file_name().to_str() {
                let _ = vmctl(&self.dir, &self.guestd, &["rm", "-f", id]);
            }
        }
    }
}
