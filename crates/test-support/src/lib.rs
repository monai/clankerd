use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

/// The executable of the program `name`, from the build that ran before the tests.
pub fn prebuilt_binary(name: &str) -> PathBuf {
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

/// Fails the test, naming the CMake target to run it with, unless it runs as the superuser.
pub fn require_superuser(target: &str) {
    assert!(
        unsafe { libc::geteuid() } == 0,
        "needs superuser access: run `mise exec -- cmake --build --preset default --target {target}`"
    );
}

pub fn skip(test: &str, why: &str) {
    // On its own line, so that CI's `grep '^SKIPPED'` finds it after libtest's progress dots.
    let notice = format!("\nSKIPPED {test}: {why}\n");
    let _ = std::io::stderr().write_all(notice.as_bytes());
}

#[cfg(unix)]
pub mod process;
