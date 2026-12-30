#[cfg(target_os = "macos")]
mod daemon;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod egress;
#[cfg(target_os = "macos")]
mod interface;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod packets;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod registry;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod subnets;
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!(
            "{} {} ({})",
            clankerd_network_ipc::channel::HELPER_PROGRAM,
            env!("CARGO_PKG_VERSION"),
            clankerd_network_ipc::channel::CHANNEL
        );
        return;
    }
    #[cfg(target_os = "macos")]
    {
        if unsafe { libc::geteuid() } != 0 {
            eprintln!(
                "{} must be started by its system LaunchDaemon",
                clankerd_network_ipc::channel::HELPER_PROGRAM
            );
            std::process::exit(1);
        }
        daemon::run();
    }
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!(
            "{} requires macOS",
            clankerd_network_ipc::channel::HELPER_PROGRAM
        );
        std::process::exit(1);
    }
}
