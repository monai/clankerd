//! Build-script helper: passes the selected channel's names from CMake's
//! `channels.json` to rustc.

use std::{collections::BTreeMap, env, fs, path::PathBuf};

pub fn emit() -> BTreeMap<String, String> {
    println!("cargo:rerun-if-env-changed=CKBUILD_CHANNELS_FILE");
    println!("cargo:rustc-check-cfg=cfg(clankerd_stable)");
    // Plain cargo and rust-analyzer run without CMake's environment.
    let file = env::var_os("CKBUILD_CHANNELS_FILE").map_or_else(
        || {
            let host = if cfg!(target_os = "macos") {
                "Darwin"
            } else {
                "Linux"
            };
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../build/cmake-{host}/channels.json"))
        },
        PathBuf::from,
    );
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}; run `cmake --preset default`",
            file.display()
        )
    });
    let json: serde_json::Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("invalid JSON in {}: {error}", file.display()));
    let channel = json["selected"]
        .as_str()
        .unwrap_or_else(|| panic!("{} has no \"selected\" channel", file.display()));
    let table = json[channel]
        .as_object()
        .unwrap_or_else(|| panic!("{} has no \"{channel}\" channel", file.display()));
    let mut names: BTreeMap<String, String> = table
        .iter()
        .map(|(key, value)| {
            let value = value
                .as_str()
                .map(str::to_owned)
                .or_else(|| value.as_u64().map(|number| number.to_string()))
                .unwrap_or_else(|| {
                    panic!(
                        "{channel}.{key} in {} is not a string or number",
                        file.display()
                    )
                });
            (key.clone(), value)
        })
        .collect();
    names.insert("channel".into(), channel.to_owned());
    if channel == "stable" {
        println!("cargo:rustc-cfg=clankerd_stable");
    }
    for (key, value) in &names {
        println!("cargo:rustc-env=CKBUILD_{}={value}", key.to_uppercase());
    }
    names
}
