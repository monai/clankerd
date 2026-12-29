mod contract;
mod streams;

use crate::registry::{Registry, layer};

// The tests drive the process-global CLANKERD_* environment; run serially.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// An image served by the local registry from files made here, so no test
/// pulls from the network. The reference is valid while the process runs.
fn local_image() -> &'static str {
    static IMAGE: std::sync::OnceLock<(Registry, String)> = std::sync::OnceLock::new();
    let (_, image) = IMAGE.get_or_init(|| {
        let registry = Registry::start();
        let layers = [layer(&[("etc/hostname", b"tools\n")])];
        let config = serde_json::json!({"Cmd": ["/bin/sh"]});
        registry.push_with_config("tools", "1", &layers, config);
        let image = format!("{}/tools:1", registry.addr);
        // SAFETY: the callers hold TEST_LOCK.
        unsafe { std::env::set_var("CLANKERD_INSECURE_REGISTRIES", &registry.addr) };
        (registry, image)
    });
    image
}
