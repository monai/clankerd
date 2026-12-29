use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The executable of the program `name`, from the build that ran before the tests.
pub fn build_binary(name: &str) -> PathBuf {
    let paths = std::env::var("CLANKERD_INTERNAL_TEST_BINARIES")
        .expect("run tests through CMake: CLANKERD_INTERNAL_TEST_BINARIES is unset");
    let paths: HashMap<String, PathBuf> = serde_json::from_str(&paths)
        .expect("CLANKERD_INTERNAL_TEST_BINARIES must be a JSON executable map");
    let path = paths
        .get(name)
        .unwrap_or_else(|| panic!("no prebuilt executable for {name}"));
    assert!(
        path.is_file(),
        "prebuilt executable missing: {}",
        path.display()
    );
    path.clone()
}

/// Lays out a guest management environment of stubs under `root`, for runs that
/// boot no machine and so execute nothing from it.
#[cfg(unix)]
pub fn write_guest_management_environment(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for name in ["sbin", "usr/sbin"] {
        std::fs::create_dir_all(root.join(name)).unwrap();
    }
    for name in [
        "sbin/mke2fs",
        "sbin/dhcpcd",
        "usr/sbin/resize2fs",
        "usr/sbin/clankerd-guestd",
    ] {
        std::fs::write(root.join(name), "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(root.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(unix)]
pub mod process;
