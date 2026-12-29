//! How `VmspawnPopulator` reports a population boot that cannot succeed. The
//! successful population is covered by `images.rs` and seam B.

use super::common;

use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::*;
use libclankerd::{BaseDiskPopulator, ErrorKind, VmspawnPopulator};

/// The directory the populator ships into the guest: guestd and mke2fs.
fn guest_dir() -> tempfile::TempDir {
    let boot = tempfile::tempdir().unwrap();
    for (name, relative) in [
        ("mke2fs", "sbin/mke2fs"),
        ("resize2fs", "usr/sbin/resize2fs"),
    ] {
        let destination = boot.path().join(relative);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::copy(common::tool(name), destination).unwrap();
    }
    std::fs::write(boot.path().join("sbin/dhcpcd"), "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(
        boot.path().join("sbin/dhcpcd"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::fs::copy(guestd_path(), boot.path().join("usr/sbin/clankerd-guestd")).unwrap();
    boot
}

fn internal_guestd_populator(guest_dir: &Path) -> VmspawnPopulator {
    VmspawnPopulator::new(vmspawn_path(), guest_dir).internal_guestd(guestd_path())
}

#[test]
fn a_missing_mke2fs_is_reported_before_anything_boots() {
    let env = Env::new();
    let guest = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(guest.path().join("usr/sbin")).unwrap();
    std::fs::copy(guestd_path(), guest.path().join("usr/sbin/clankerd-guestd")).unwrap();
    let target = env.root().join("disk");
    std::fs::create_dir(&target).unwrap();
    let err = internal_guestd_populator(guest.path())
        .populate(&target, 1 << 30, &mut Cursor::new(Vec::new()))
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unavailable);
    assert!(err.message().contains("mke2fs"), "{err}");
}

#[test]
fn a_silent_helper_crash_reports_its_signal_and_preserves_diagnostics() {
    let env = Env::new();
    let guest = guest_dir();
    let fake = env.root().join("fake-vmspawn");
    std::fs::write(&fake, "#!/bin/sh\nkill -TERM $$\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let target = env.root().join("disk");
    std::fs::create_dir(&target).unwrap();
    let err = VmspawnPopulator::new(fake, guest.path())
        .populate(&target, 1 << 30, &mut Cursor::new(Vec::new()))
        .unwrap_err();
    assert!(err.message().contains("population boot:"), "{err}");
    assert!(err.message().contains("signal: 15"), "{err}");
    let diagnostics = err.message().rsplit_once("diagnostics: ").unwrap().1;
    let diagnostics = Path::new(diagnostics.trim_end_matches(')'));
    assert!(diagnostics.join("vmspawn.json").exists());
    assert!(diagnostics.join("vmspawn.log").exists());
    std::fs::remove_dir_all(diagnostics).unwrap();
}
