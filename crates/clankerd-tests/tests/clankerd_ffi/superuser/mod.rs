mod contract;
mod streams;

use std::path::Path;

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

fn engine_at(scratch: &Path) -> std::sync::Arc<ClankerdEngine> {
    static ENVIRONMENT: std::sync::Once = std::sync::Once::new();
    ENVIRONMENT.call_once(|| {
        // Never per test: its content does not depend on the scratch dir.
        let guest_management = Box::leak(Box::new(tempfile::tempdir().expect("scratch dir")));
        let variables = [
            (
                "CLANKERD_INTERNAL_HYPERVISOR_GUESTD",
                test_support::prebuilt_binary("clankerd-guestd"),
            ),
            (
                "CLANKERD_INTERNAL_HYPERVISOR_VMSPAWN",
                test_support::prebuilt_binary("clankerd-vmspawn"),
            ),
            (
                "CLANKERD_INTERNAL_HYPERVISOR_GUEST_MANAGEMENT_ENVIRONMENT",
                crate::libclankerd::common::guest_management_environment(guest_management.path()),
            ),
        ];
        for (name, value) in variables {
            // SAFETY: runs once, before the first engine of this process exists.
            unsafe { std::env::set_var(name, value) };
        }
    });
    engine_open(ClankerdEngineOptions {
        state_dir: Some(scratch.join("state").to_string_lossy().into_owned()),
        cache_dir: Some(scratch.join("cache").to_string_lossy().into_owned()),
        runtime_dir: Some(scratch.join("runtime").to_string_lossy().into_owned()),
        insecure_registries: Some(vec![local_registry().0.addr.clone()]),
    })
    .expect("engine open")
}
