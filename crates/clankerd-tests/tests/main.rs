//! Every end-to-end test, one folder per crate.

#[cfg(all(target_os = "linux", not(clankerd_stable)))]
mod clankerd_ffi;
#[cfg(target_os = "linux")]
mod clankerd_guestd;
#[cfg(target_os = "linux")]
mod clankerd_mcp;
mod clankerd_network_ipc;
#[cfg(target_os = "linux")]
mod libclankerd;
#[cfg(target_os = "linux")]
mod registry;
mod vmctl;
