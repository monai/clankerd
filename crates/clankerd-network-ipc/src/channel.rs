//! Compile-time channel: the only source of channel-dependent names in
//! the Rust crates.
//!
//! `CLANKERD_INTERNAL_CHANNEL=stable|dev` at build time (see `build.rs`,
//! which sets `cfg(clankerd_stable)`); dev is the default. Every crate
//! takes program, helper, directory, pool and signing names from here,
//! never from literals. CMakeLists.txt and `verify-package.py` duplicate
//! the same table in their own languages. Only the selected channel's
//! branch is compiled, so a build carries only its own channel's strings.

macro_rules! channel_const {
    ($name:ident : $ty:ty, stable => $stable:expr, dev => $dev:expr) => {
        #[cfg(clankerd_stable)]
        pub const $name: $ty = $stable;
        #[cfg(not(clankerd_stable))]
        pub const $name: $ty = $dev;
    };
}

channel_const!(CHANNEL: &str, stable => "stable", dev => "dev");
channel_const!(IS_STABLE: bool, stable => true, dev => false);
channel_const!(CLI_PROGRAM: &str, stable => "vmctl", dev => concat!("vmctl", "-dev"));
channel_const!(MCP_PROGRAM: &str, stable => "clankerd-mcp", dev => concat!("clankerd-mcp", "-dev"));
channel_const!(HELPER_LABEL: &str, stable => "io.clankerd.network", dev => concat!("io.clankerd.network", ".dev"));
channel_const!(HELPER_PROGRAM: &str, stable => "clankerd-network", dev => concat!("clankerd-network", "-dev"));
// HELPER_LOG is HELPER_PROGRAM plus `.log` (not derived from HELPER_LABEL).
channel_const!(HELPER_LOG: &str, stable => "clankerd-network.log", dev => concat!("clankerd-network", "-dev.log"));
channel_const!(DIRECTORY_NAME: &str, stable => "clankerd", dev => concat!("clankerd", "-dev"));
channel_const!(SIGNING_PREFIX: &str, stable => "io.clankerd.", dev => concat!("io.clankerd.", "dev."));
channel_const!(ROGER_ROGER_BUNDLE_ID: &str, stable => "io.clankerd.rogerroger", dev => concat!("io.clankerd.rogerroger", ".dev"));
channel_const!(AUTOMATIC_IPV4_FIRST: u8, stable => 65, dev => 160);
channel_const!(AUTOMATIC_IPV4_LAST: u8, stable => 127, dev => 223);

/// Mach service name: the same string as the helper label.
pub const MACH_SERVICE: &str = HELPER_LABEL;

pub fn signing_identifier(program: &str) -> String {
    format!("{SIGNING_PREFIX}{program}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names_follow_the_build_channel() {
        let expected = match CHANNEL {
            "stable" => (
                "vmctl",
                "clankerd-mcp",
                "io.clankerd.network",
                "clankerd-network",
                "clankerd-network.log",
                "clankerd",
                "io.clankerd.",
                "io.clankerd.rogerroger",
                65u8,
                127u8,
            ),
            "dev" => (
                "vmctl-dev",
                "clankerd-mcp-dev",
                "io.clankerd.network.dev",
                "clankerd-network-dev",
                "clankerd-network-dev.log",
                "clankerd-dev",
                "io.clankerd.dev.",
                "io.clankerd.rogerroger.dev",
                160u8,
                223u8,
            ),
            other => panic!("unexpected channel {other}"),
        };
        let (cli, mcp, label, helper_program, log, dir, prefix, bundle, first, last) = expected;
        assert_eq!(CLI_PROGRAM, cli);
        assert_eq!(MCP_PROGRAM, mcp);
        assert_eq!(HELPER_LABEL, label);
        assert_eq!(HELPER_PROGRAM, helper_program);
        assert_eq!(MACH_SERVICE, label);
        assert_eq!(HELPER_LOG, log);
        assert_eq!(DIRECTORY_NAME, dir);
        assert_eq!(SIGNING_PREFIX, prefix);
        assert_eq!(ROGER_ROGER_BUNDLE_ID, bundle);
        assert_eq!(AUTOMATIC_IPV4_FIRST, first);
        assert_eq!(AUTOMATIC_IPV4_LAST, last);
        assert_eq!(IS_STABLE, CHANNEL == "stable");
        assert_eq!(signing_identifier(cli), format!("{prefix}{cli}"));
    }
}
