//! Shared by build scripts: reads the channel names CMake writes to
//! `channels.json` and passes them to rustc.

use std::{collections::BTreeMap, env, fs, path::PathBuf};

/// Sets `cfg(clankerd_stable)` and `CKBUILD_<NAME>` for every name of the
/// selected channel, and returns the names. The file is `CKBUILD_CHANNELS_FILE`
/// or, for plain `cargo`, the default preset's `build/cmake/channels.json`.
pub fn emit() -> BTreeMap<String, String> {
    println!("cargo:rerun-if-env-changed=CKBUILD_CHANNELS_FILE");
    println!("cargo:rustc-check-cfg=cfg(clankerd_stable)");
    let file = env::var_os("CKBUILD_CHANNELS_FILE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/cmake/channels.json"),
        PathBuf::from,
    );
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}; configure with CMake",
            file.display()
        )
    });
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let channel = json["selected"].as_str().unwrap().to_owned();
    let mut names: BTreeMap<String, String> = json[&channel]
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| (key.clone(), value.to_string().trim_matches('"').to_owned()))
        .collect();
    names.insert("channel".into(), channel.clone());
    if channel == "stable" {
        println!("cargo:rustc-cfg=clankerd_stable");
    }
    for (key, value) in &names {
        println!("cargo:rustc-env=CKBUILD_{}={value}", key.to_uppercase());
    }
    names
}
