//! Channel names, set at build time from CMake's `channels.json` (see
//! `build-support/channels.rs`). Every crate takes program, helper, directory
//! and signing names from here, never from literals.

pub const CHANNEL: &str = env!("CKBUILD_CHANNEL");
pub const IS_STABLE: bool = cfg!(clankerd_stable);
pub const CLI_PROGRAM: &str = env!("CKBUILD_CLI_PROGRAM");
pub const MCP_PROGRAM: &str = env!("CKBUILD_MCP_PROGRAM");
pub const HELPER_LABEL: &str = env!("CKBUILD_HELPER_LABEL");
pub const HELPER_PROGRAM: &str = env!("CKBUILD_HELPER_PROGRAM");
pub const HELPER_LOG: &str = env!("CKBUILD_HELPER_LOG");
pub const DIRECTORY_NAME: &str = env!("CKBUILD_DIRECTORY_NAME");
pub const SIGNING_PREFIX: &str = env!("CKBUILD_SIGNING_PREFIX");
pub const ROGER_ROGER_BUNDLE_ID: &str = env!("CKBUILD_ROGER_ROGER_BUNDLE_ID");
pub const AUTOMATIC_IPV4_FIRST: u8 = octet(env!("CKBUILD_POOL_FIRST"));
pub const AUTOMATIC_IPV4_LAST: u8 = octet(env!("CKBUILD_POOL_LAST"));

/// Mach service name: the same string as the helper label.
pub const MACH_SERVICE: &str = HELPER_LABEL;

const fn octet(digits: &str) -> u8 {
    let bytes = digits.as_bytes();
    let mut value = 0;
    let mut i = 0;
    while i < bytes.len() {
        value = value * 10 + (bytes[i] - b'0');
        i += 1;
    }
    value
}
