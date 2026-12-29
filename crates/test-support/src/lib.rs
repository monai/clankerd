use std::collections::HashMap;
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

#[cfg(unix)]
pub mod process;
