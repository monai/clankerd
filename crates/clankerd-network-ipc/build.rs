use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=src/xpc.c");
    println!("cargo:rerun-if-env-changed=CLANKERD_INTERNAL_CHANNEL");
    println!("cargo:rustc-check-cfg=cfg(clankerd_stable)");
    // Channel (dev default) selects the compiled branch in src/channel.rs
    // and the Mach service compiled into xpc.c.
    let stable = match env::var("CLANKERD_INTERNAL_CHANNEL").as_deref() {
        Ok("stable") => true,
        Ok("dev") | Err(_) => false,
        Ok(other) => panic!("CLANKERD_INTERNAL_CHANNEL must be stable or dev, got {other:?}"),
    };
    if stable {
        println!("cargo:rustc-cfg=clankerd_stable");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("xpc.o");
    let mut cc = if env::var("HOST").unwrap().contains("apple-darwin") {
        let mut command = Command::new("xcrun");
        command.arg("clang");
        command
    } else {
        let mut command = Command::new("zig");
        command.args(["cc", "-target", "aarch64-macos", "-DCLANKERD_CROSS=1"]);
        command
    };
    let service = format!("io.clankerd.network{}", if stable { "" } else { ".dev" });
    assert!(
        cc.args([
            "-fblocks",
            "-O2",
            "-mmacosx-version-min=15.0",
            &format!("-DCLANKERD_NETWORK_SERVICE=\"{service}\""),
            "-c",
            "src/xpc.c",
            "-o"
        ])
        .arg(&object)
        .status()
        .unwrap()
        .success()
    );
    assert!(
        Command::new("ar")
            .arg("crs")
            .arg(out.join("libclankerd_xpc.a"))
            .arg(object)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=clankerd_xpc");
    println!("cargo:rustc-link-lib=framework=Security");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
}
