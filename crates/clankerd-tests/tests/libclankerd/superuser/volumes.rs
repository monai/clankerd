use std::os::unix::process::CommandExt;

/// The ordinary test with the same name needs a process without superuser access:
/// the permission it removes does not stop the superuser.
#[test]
fn failed_update_persistence_rolls_back_all_new_volumes_and_preserves_saved_configuration() {
    test_support::require_superuser("test-end-to-end-superuser");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "libclankerd::volumes::failed_update_persistence_rolls_back_all_new_volumes_and_preserves_saved_configuration",
            "--nocapture",
        ])
        .gid(65534)
        .uid(65534)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
