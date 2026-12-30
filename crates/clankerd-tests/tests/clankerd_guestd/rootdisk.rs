//! clankerd-guestd's varlink interface, real binary, nothing faked.
//!
//! Tests that need privileges (chown to foreign owners, mknod, trusted
//! xattrs, mounting) are in `superuser`.

use super::common;

use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};

use clankerd_proto::rootdisk::{FormatExt4, METHOD_FORMAT_EXT4, UnpackSummary};
use common::tarbuild::{Meta, Tb};
use common::{
    Guestd, boot_dir_with_mke2fs, debugfs, e2fsck_clean, lstat, unpack, unpack_ok, xattr_get,
};

#[test]
fn unpacks_files_dirs_and_symlinks_with_modes_sizes_and_mtimes() {
    let tar = Tb::new()
        .dir("etc/", Meta::default().mode(0o755).mtime(1_600_000_000))
        .file(
            "etc/passwd",
            b"root:x:0:0\n",
            Meta::default().mode(0o640).mtime(1_650_000_000),
        )
        .file("bin/tool", b"#!/bin/sh\n", Meta::default().mode(0o4755))
        .symlink("etc/link", "passwd", Meta::default().mode(0o777))
        .finish();

    let (dir, reply) = unpack(&tar);
    assert_eq!(reply.error, None);
    let summary: UnpackSummary = serde_json::from_value(reply.parameters).unwrap();
    assert_eq!(
        summary,
        UnpackSummary {
            entries: 4,
            bytes: 21
        }
    );

    let root = dir.path();
    let passwd = lstat(root, "etc/passwd");
    assert_eq!(passwd.permissions().mode() & 0o7777, 0o640);
    assert_eq!(passwd.len(), 11);
    assert_eq!(passwd.mtime(), 1_650_000_000);
    assert_eq!(fs::read(root.join("etc/passwd")).unwrap(), b"root:x:0:0\n");
    assert_eq!(lstat(root, "etc").mtime(), 1_600_000_000);
    assert_eq!(lstat(root, "etc").permissions().mode() & 0o7777, 0o755);
    assert!(lstat(root, "bin").is_dir());
    assert_eq!(
        lstat(root, "bin/tool").permissions().mode() & 0o7777,
        0o4755
    );
    let link = lstat(root, "etc/link");
    assert!(link.file_type().is_symlink());
    assert_eq!(
        fs::read_link(root.join("etc/link")).unwrap().to_str(),
        Some("passwd")
    );
    assert_eq!(link.mtime(), 1_700_000_000);
}

#[test]
fn hardlinks_share_an_inode_and_fifos_are_created() {
    let tar = Tb::new()
        .file("a", b"data", Meta::default().mode(0o600))
        .hardlink("b", "a", Meta::default().mode(0o600))
        .fifo("pipe", Meta::default().mode(0o660))
        .finish();
    let dir = unpack_ok(&tar);
    let (a, b) = (lstat(dir.path(), "a"), lstat(dir.path(), "b"));
    assert_eq!(a.ino(), b.ino());
    assert_eq!(a.nlink(), 2);
    let pipe = lstat(dir.path(), "pipe");
    assert!(pipe.file_type().is_fifo());
    assert_eq!(pipe.permissions().mode() & 0o7777, 0o660);
}

#[test]
fn user_xattrs_including_binary_values_are_applied() {
    let tar = Tb::new()
        .file(
            "x",
            b"",
            Meta::default()
                .pax("SCHILY.xattr.user.text", b"hello")
                .pax("SCHILY.xattr.user.bin", &[0, 1, 2, 255]),
        )
        .finish();
    let dir = unpack_ok(&tar);
    match xattr_get(&dir.path().join("x"), "user.text") {
        Some(v) => {
            assert_eq!(v, b"hello");
            assert_eq!(
                xattr_get(&dir.path().join("x"), "user.bin").unwrap(),
                [0, 1, 2, 255]
            );
        }
        None => test_support::skip("user_xattrs", "filesystem under TMPDIR has no user xattrs"),
    }
}

#[test]
fn entries_escaping_the_target_are_rejected() {
    let outside = tempfile::tempdir().unwrap();
    let tar = Tb::new()
        .symlink("escape", outside.path().to_str().unwrap(), Meta::default())
        .file("escape/pwned", b"x", Meta::default())
        .finish();
    let (_dir, reply) = unpack(&tar);
    assert!(reply.error.is_some(), "expected an error reply");
    assert!(!outside.path().join("pwned").exists());

    let tar = Tb::new()
        .file_raw_name("../up", b"x", Meta::default())
        .finish();
    let (_dir, reply) = unpack(&tar);
    assert!(reply.error.is_some());
}

#[test]
fn formatted_image_is_clean_ext4_of_the_requested_size() {
    let boot = boot_dir_with_mke2fs();
    let guestd = Guestd::spawn(boot.path());
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("root.ext4");
    fs::File::create(&image).unwrap();

    let reply = guestd.call(
        METHOD_FORMAT_EXT4,
        &FormatExt4 {
            device: image.to_str().unwrap().into(),
            size: Some(64 << 20),
            label: Some("clankerd".into()),
        },
    );
    assert_eq!(reply.error, None, "{:?}", reply.parameters);

    assert_eq!(fs::metadata(&image).unwrap().len(), 64 << 20);
    assert!(fs::metadata(&image).unwrap().blocks() * 512 < 32 << 20);
    e2fsck_clean(&image);
    let stats = debugfs(&image, "stats");
    assert!(
        stats.contains("Filesystem volume name:   clankerd"),
        "{stats}"
    );
    assert!(stats.contains("extent"), "{stats}");
    assert!(stats.contains("Block size:               4096"), "{stats}");
}

#[test]
fn formatting_without_a_shipped_mke2fs_fails_with_a_clear_message() {
    let empty_boot = tempfile::tempdir().unwrap();
    let guestd = Guestd::spawn(empty_boot.path());
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("root.ext4");
    fs::File::create(&image).unwrap();
    let reply = guestd.call(
        METHOD_FORMAT_EXT4,
        &FormatExt4 {
            device: image.to_str().unwrap().into(),
            size: Some(8 << 20),
            label: None,
        },
    );
    assert_eq!(
        reply.error.as_deref(),
        Some(clankerd_proto::rootdisk::ERROR_FAILED)
    );
    assert!(
        reply.parameters["message"]
            .as_str()
            .unwrap()
            .contains("mke2fs")
    );
}
