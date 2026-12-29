use std::process::Command;

#[test]
fn version_flag_prints_name_and_semver() {
    let out = Command::new(test_support::prebuilt_binary("vmctl"))
        .arg("--version")
        .output()
        .expect("run vmctl");
    assert!(out.status.success(), "exit status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let mut words = stdout.split_whitespace();
    let name = words
        .next()
        .unwrap_or_else(|| panic!("unexpected output: {stdout:?}"));
    let (expected_name, channel) = match std::env::var("CKBUILD_CHANNEL").as_deref() {
        Ok("stable") => ("vmctl", "stable"),
        _ => ("vmctl-dev", "dev"),
    };
    assert_eq!(name, expected_name, "unexpected output: {stdout:?}");
    let version = words
        .next()
        .unwrap_or_else(|| panic!("unexpected output: {stdout:?}"));
    let parts: Vec<&str> = version.split('.').collect();
    assert_eq!(parts.len(), 3, "not semver: {version:?}");
    assert!(
        parts.iter().all(|p| p.parse::<u32>().is_ok()),
        "not semver: {version:?}"
    );
    assert!(
        stdout.contains(channel),
        "version must print the channel {channel}: {stdout:?}"
    );
}
