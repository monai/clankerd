use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Cargo is the source of truth for executable paths, including instrumented builds.
pub fn build_binary(package: &str) -> PathBuf {
    if let Some(paths) = std::env::var_os("CLANKERD_INTERNAL_TEST_BINARIES") {
        let paths: HashMap<String, PathBuf> = serde_json::from_str(&paths.to_string_lossy())
            .expect("CLANKERD_INTERNAL_TEST_BINARIES must be a JSON executable map");
        let path = paths
            .get(package)
            .unwrap_or_else(|| panic!("no prebuilt executable for {package}"));
        assert!(
            path.is_file(),
            "prebuilt executable missing: {}",
            path.display()
        );
        return path.clone();
    }
    cargo_build(package, &[package])
}

/// Builds `binaries` of `package` and returns the first one's executable.
fn cargo_build(package: &str, binaries: &[&str]) -> PathBuf {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.args(["build", "--locked", "--message-format=json", "-p", package]);
    for binary in binaries {
        command.args(["--bin", binary]);
    }
    let executable = std::env::current_exe().expect("current test executable");
    let profile = executable
        .parent()
        .and_then(|deps| deps.parent())
        .and_then(|directory| directory.file_name())
        .and_then(|name| name.to_str())
        .expect("Cargo test profile directory");
    command.args([
        "--profile",
        if profile == "debug" { "dev" } else { profile },
    ]);
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .expect("run cargo build");
    assert!(output.status.success(), "building {package} failed");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find_map(|message| {
            if message["reason"] == "compiler-artifact" && message["target"]["name"] == binaries[0]
            {
                message["executable"].as_str().map(PathBuf::from)
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("cargo reported no executable for {}", binaries[0]))
}

/// Builds the internal fake vmspawn, and the fake guestd it execs from the
/// same directory, and returns the vmspawn's path.
pub fn built_fake_vmspawn() -> PathBuf {
    cargo_build(
        "libclankerd",
        &[
            "clankerd-internal-fake-vmspawn",
            "clankerd-internal-fake-guestd",
        ],
    )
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
