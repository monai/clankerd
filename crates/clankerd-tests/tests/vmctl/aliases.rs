//! Convenience spellings are the canonical commands.
use super::common;
use common::text;

#[test]
fn every_shortcut_shares_help_and_invocation_errors_with_its_canonical_command() {
    // Clap builds a shortcut's usage from the root bin_name plus the
    // shortcut name (depth 1), so it differs from the canonical depth-2
    // usage only by the resource token. Ticket 05 pins the root bin_name
    // to the channel program, so derive it here instead of assuming
    // the pre-channel binary file name `vmctl`.
    let program = match std::env::var("CKBUILD_CHANNEL").as_deref() {
        Ok("stable") => "vmctl",
        _ => "vmctl-dev",
    };
    for (shortcut, resource, action) in [
        ("create", "machine", "create"),
        ("run", "machine", "run"),
        ("ps", "machine", "ls"),
        ("inspect", "machine", "inspect"),
        ("start", "machine", "start"),
        ("stop", "machine", "stop"),
        ("kill", "machine", "kill"),
        ("update", "machine", "update"),
        ("reimage", "machine", "reimage"),
        ("rm", "machine", "rm"),
        ("exec", "machine", "exec"),
        ("logs", "machine", "logs"),
        ("pull", "image", "pull"),
        ("images", "image", "ls"),
        ("rmi", "image", "rm"),
    ] {
        let invoke = |args: &[&str]| {
            std::process::Command::new(test_support::prebuilt_binary("vmctl"))
                .args(args)
                .output()
                .unwrap()
        };
        let canonical = invoke(&[resource, action, "--help"]);
        let alias = invoke(&[shortcut, "--help"]);
        assert!(canonical.status.success());
        assert!(alias.status.success());
        let canonical_usage = |bytes: &[u8]| {
            text(bytes).replace(
                &format!("Usage: {program} {shortcut}"),
                &format!("Usage: {program} {resource} {action}"),
            )
        };
        assert_eq!(
            canonical_usage(&alias.stdout),
            text(&canonical.stdout),
            "{shortcut}"
        );
        let canonical = invoke(&[resource, action, "--unknown-option"]);
        let alias = invoke(&[shortcut, "--unknown-option"]);
        assert_eq!(canonical.status.code(), Some(2));
        assert_eq!(alias.status.code(), Some(2));
        assert_eq!(
            canonical_usage(&alias.stderr),
            text(&canonical.stderr),
            "{shortcut}"
        );
    }
}
