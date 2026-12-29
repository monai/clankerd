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

/// A scratch directory and an engine over it, or `None` with a notice when
/// not root: populating a root disk mounts it. Keep the guard while the test runs.
fn open_engine(
    test: &str,
) -> Option<(
    tempfile::TempDir,
    std::sync::Arc<ClankerdEngine>,
    std::sync::MutexGuard<'static, ()>,
)> {
    if !crate::libclankerd::common::is_root() {
        test_support::skip(test, "needs root (run end-to-end as root)");
        return None;
    }
    let serial = POPULATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let scratch = tempfile::tempdir().expect("scratch dir");
    let engine = engine_open(engine_options(scratch.path())).expect("engine open");
    Some((scratch, engine, serial))
}

/// Engine options for a run of `clankerd-guestd` under `clankerd-vmspawn`, all state under `scratch`.
fn engine_options(scratch: &Path) -> ClankerdEngineOptions {
    ClankerdEngineOptions {
        state_dir: Some(scratch.join("state").to_string_lossy().into_owned()),
        cache_dir: Some(scratch.join("cache").to_string_lossy().into_owned()),
        runtime_dir: Some(scratch.join("runtime").to_string_lossy().into_owned()),
        insecure_registries: Some(vec![local_registry().0.addr.clone()]),
        internal_hypervisor_guestd: Some(
            test_support::prebuilt_binary("clankerd-guestd")
                .to_string_lossy()
                .into_owned(),
        ),
        internal_hypervisor_vmspawn: Some(
            test_support::prebuilt_binary("clankerd-vmspawn")
                .to_string_lossy()
                .into_owned(),
        ),
        internal_hypervisor_guest_management_environment: Some(
            crate::libclankerd::common::guest_management_environment_source()
                .to_string_lossy()
                .into_owned(),
        ),
    }
}
