//! Shared seam A harness: a real `Engine` over a temp directory whose only
//! fake is the `Vmm` (clankerd-guestd as a local process, unix sockets for vsock).
#![allow(dead_code)]

pub mod registry;
pub mod tarcompare;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use libclankerd::vmm::InternalLocalProcessVmm;
use libclankerd::{Engine, EngineConfig, HostConfig, MachineConfig, MachineHandle, Vmm};

pub use test_support::build_binary as built;

pub fn guestd_path() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| built("clankerd-guestd")).clone()
}

pub fn vmspawn_path() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| built("clankerd-vmspawn")).clone()
}

pub struct Env {
    pub dir: tempfile::TempDir,
}

impl Drop for Env {
    fn drop(&mut self) {
        if !self.root().join("state/machines").exists() {
            return;
        }
        let engine = self.engine();
        if let Ok(machines) = engine.list(true) {
            for machine in machines {
                let _ = engine
                    .get(&machine.id)
                    .and_then(|machine| machine.remove(true));
            }
        }
    }
}

impl Env {
    pub fn new() -> Self {
        Env {
            dir: tempfile::Builder::new().prefix("lc").tempdir().unwrap(),
        }
    }

    pub fn config(&self, vmm: Arc<dyn Vmm>) -> EngineConfig {
        let mut cfg = EngineConfig::new(self.dir.path().join("state"), self.dir.path().join("run"));
        cfg.vmm = vmm;
        cfg.start_timeout = Duration::from_secs(20);
        cfg
    }

    pub fn engine(&self) -> Engine {
        Engine::new(self.config(Arc::new(InternalLocalProcessVmm::new(guestd_path())))).unwrap()
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }
}

pub fn sh(script: &str) -> MachineConfig {
    MachineConfig {
        image: "placeholder:latest".into(),
        entrypoint: vec!["/bin/sh".into(), "-c".into()],
        cmd: vec![script.into()],
        ..Default::default()
    }
}

pub fn create(engine: &Engine, name: &str, script: &str) -> MachineHandle {
    engine
        .create(Some(name), sh(script), HostConfig::default())
        .unwrap()
}

/// Stands in for the population boot: stores the merged tar it is handed in the
/// base disk, and counts its runs.
#[derive(Default)]
pub struct TarCapture {
    pub runs: std::sync::atomic::AtomicUsize,
}

impl libclankerd::BaseDiskPopulator for TarCapture {
    fn populate(
        &self,
        base_disk: &Path,
        size: u64,
        tar: &mut dyn std::io::Read,
    ) -> libclankerd::Result<()> {
        self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert!(size >= 1 << 30, "root disks leave headroom: {size}");
        let mut out = std::fs::File::create(base_disk)?;
        std::io::copy(tar, &mut out)?;
        Ok(())
    }
}

/// A boot directory holding the host's mke2fs (stands in for the shipped static one).
pub fn boot_dir_with_mke2fs() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("boot").tempdir().unwrap();
    let mke2fs = match std::env::var_os("CLANKERD_INTERNAL_TEST_TOOLS") {
        Some(d) => PathBuf::from(d).join("mke2fs"),
        None => ["/usr/sbin/mke2fs", "/sbin/mke2fs", "/usr/bin/mke2fs"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
            .expect("mke2fs (e2fsprogs) must be installed"),
    };
    std::fs::create_dir_all(dir.path().join("sbin")).unwrap();
    std::os::unix::fs::symlink(mke2fs, dir.path().join("sbin/mke2fs")).unwrap();
    dir
}

/// Polls `ok` every 20 ms for up to 15 s.
pub fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !ok() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until `path` exists (a workload says it is ready).
pub fn wait_for_file(path: &Path) {
    wait_for(&path.display().to_string(), || path.exists());
}

pub fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// Runs `e2fsck -fn` on an image and fails the test if it is not clean.
pub fn e2fsck_clean(image: &Path) {
    let out = Command::new(tool("e2fsck"))
        .arg("-fn")
        .arg(image)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "e2fsck -fn failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

pub fn debugfs(image: &Path, request: &str) -> String {
    let out = Command::new(tool("debugfs"))
        .args(["-R", request])
        .arg(image)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn tool(name: &str) -> String {
    std::env::var_os("CLANKERD_INTERNAL_TEST_TOOLS")
        .map(|dir| PathBuf::from(dir).join(name).to_string_lossy().into_owned())
        .into_iter()
        .chain(
            ["/usr/sbin", "/sbin", "/usr/bin"]
                .into_iter()
                .map(|dir| format!("{dir}/{name}")),
        )
        .find(|path| Path::new(path).exists())
        .unwrap_or_else(|| panic!("{name} (e2fsprogs) must be installed"))
}

/// Finish the command under test, then explicitly shut down its persistent machine.
pub fn finish_workload_and_stop(
    machine: &MachineHandle,
) -> libclankerd::Result<libclankerd::WaitResult> {
    let result = machine.wait_workload()?;
    machine.stop(Duration::from_secs(10))?;
    Ok(result)
}

/// Guest management environment fixture for the local VMM protocol stand-in.
pub fn guest_management_environment_source() -> PathBuf {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("usr/sbin")).unwrap();
        std::fs::create_dir_all(root.path().join("sbin")).unwrap();
        std::fs::copy(guestd_path(), root.path().join("usr/sbin/clankerd-guestd")).unwrap();
        for (name, relative) in [
            ("mke2fs", "sbin/mke2fs"),
            ("resize2fs", "usr/sbin/resize2fs"),
        ] {
            std::fs::copy(tool(name), root.path().join(relative)).unwrap();
        }
        std::fs::write(root.path().join("sbin/dhcpcd"), "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(
            root.path().join("sbin/dhcpcd"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        root
    })
    .path()
    .to_owned()
}
