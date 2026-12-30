mod contract;
mod streams;

use std::path::{Path, PathBuf};

use clankerd_ffi::{ClankerdEngine, ClankerdEngineOptions, engine_open};

use crate::registry::{Registry, layer};

/// An image served by the local registry from files made here, so no test
/// pulls from the network. The reference is valid while the process runs.
fn local_registry() -> &'static (Registry, String) {
    static IMAGE: std::sync::OnceLock<(Registry, String)> = std::sync::OnceLock::new();
    IMAGE.get_or_init(|| {
        let registry = Registry::start();
        let layers = [layer(&[("etc/hostname", b"tools\n")])];
        let config = serde_json::json!({"Cmd": ["/bin/sh"]});
        registry.push_with_config("tools", "1", &layers, config);
        let image = format!("{}/tools:1", registry.addr);
        (registry, image)
    })
}

fn local_image() -> &'static str {
    &local_registry().1
}

// Concurrent population boots race for loop devices.
static POPULATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn open_engine() -> (
    tempfile::TempDir,
    std::sync::Arc<ClankerdEngine>,
    std::sync::MutexGuard<'static, ()>,
) {
    let serial = POPULATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let scratch = tempfile::tempdir().expect("scratch dir");
    let engine = engine_at(scratch.path());
    (scratch, engine, serial)
}

/// The internal hypervisor comes from the environment, as in a shipped app.
/// Callers hold `POPULATION`, so no other thread reads the environment.
fn engine_at(scratch: &Path) -> std::sync::Arc<ClankerdEngine> {
    let path = |p: PathBuf| p.into_os_string();
    // SAFETY: serialized by `POPULATION`.
    unsafe {
        std::env::set_var(
            "CLANKERD_INTERNAL_HYPERVISOR_GUESTD",
            path(test_support::prebuilt_binary("clankerd-guestd")),
        );
        std::env::set_var(
            "CLANKERD_INTERNAL_HYPERVISOR_VMSPAWN",
            path(test_support::prebuilt_binary("clankerd-vmspawn")),
        );
        std::env::set_var(
            "CLANKERD_INTERNAL_HYPERVISOR_GUEST_MANAGEMENT_ENVIRONMENT",
            path(crate::libclankerd::common::guest_management_environment(
                scratch,
            )),
        );
    }
    engine_open(ClankerdEngineOptions {
        state_dir: Some(scratch.join("state").to_string_lossy().into_owned()),
        cache_dir: Some(scratch.join("cache").to_string_lossy().into_owned()),
        runtime_dir: Some(scratch.join("runtime").to_string_lossy().into_owned()),
        insecure_registries: Some(vec![local_registry().0.addr.clone()]),
    })
    .expect("engine open")
}
