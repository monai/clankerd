use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=CKBUILD_CHANNEL");
    println!("cargo:rustc-check-cfg=cfg(clankerd_stable)");
    let stable = match env::var("CKBUILD_CHANNEL").as_deref() {
        Ok("stable") => true,
        Ok("dev") | Err(_) => false,
        Ok(other) => panic!("CKBUILD_CHANNEL must be stable or dev, got {other:?}"),
    };
    if stable {
        println!("cargo:rustc-cfg=clankerd_stable");
    }
}
