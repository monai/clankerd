/// The value in `slot`, made by `create` when no test holds it: tests that run
/// together share one machine, and the last one to finish drops it.
#[cfg(target_os = "linux")]
fn shared<T>(
    slot: &std::sync::Mutex<std::sync::Weak<T>>,
    create: impl FnOnce() -> T,
) -> std::sync::Arc<T> {
    let mut slot = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    slot.upgrade().unwrap_or_else(|| {
        let value = std::sync::Arc::new(create());
        *slot = std::sync::Arc::downgrade(&value);
        value
    })
}

#[cfg(all(target_os = "linux", not(clankerd_stable)))]
mod clankerd_ffi;
#[cfg(target_os = "linux")]
mod clankerd_guestd;
#[cfg(all(target_os = "linux", not(clankerd_stable)))]
mod clankerd_mcp;
mod clankerd_network_ipc;
#[cfg(all(target_os = "linux", not(clankerd_stable)))]
mod libclankerd;
#[cfg(target_os = "linux")]
mod registry;
mod vmctl;
