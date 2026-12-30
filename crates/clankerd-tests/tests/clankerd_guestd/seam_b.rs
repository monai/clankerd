//! Seam B: clankerd-guestd's varlink interface, real binary, nothing faked.
//!
//! Tests that need privileges (chown to foreign owners, mknod, trusted
//! xattrs, mounting) are in `superuser`.

use super::common;

use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use clankerd_proto::rootdisk::{METHOD_UNPACK_TAR, UnpackSummary, UnpackTar};
use common::tarbuild::{Meta, Tb};
use common::{Guestd, boot_dir_with_mke2fs};

/// Unpacks `tar` into a fresh directory through guestd and returns the directory.
fn unpack(tar: &[u8]) -> (tempfile::TempDir, clankerd_proto::varlink::Reply) {
    let boot = boot_dir_with_mke2fs();
    let guestd = Guestd::spawn(boot.path());
    let target = tempfile::Builder::new().prefix("root").tempdir().unwrap();
    let reply = guestd.call_with_stream(
        METHOD_UNPACK_TAR,
        &UnpackTar {
            target: target.path().to_str().unwrap().into(),
        },
        &mut &tar[..],
    );
    (target, reply)
}

pub(super) fn unpack_ok(tar: &[u8]) -> tempfile::TempDir {
    let (dir, reply) = unpack(tar);
    assert_eq!(reply.error, None, "{:?}", reply.parameters);
    dir
}

pub(super) fn lstat(root: &Path, rel: &str) -> fs::Metadata {
    fs::symlink_metadata(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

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

pub(super) fn xattr_get(path: &Path, name: &str) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    let p = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let n = std::ffi::CString::new(name).unwrap();
    let mut buf = vec![0u8; 65536];
    let r = unsafe { libc::lgetxattr(p.as_ptr(), n.as_ptr(), buf.as_mut_ptr().cast(), buf.len()) };
    if r < 0 {
        return None;
    }
    buf.truncate(r as usize);
    Some(buf)
}

use clankerd_proto::rootdisk::{FormatExt4, METHOD_FORMAT_EXT4};
use std::process::Command;

fn tool(name: &str) -> String {
    std::env::var_os("CLANKERD_INTERNAL_TEST_TOOLS")
        .map(|dir| PathBuf::from(dir).join(name).to_string_lossy().into_owned())
        .into_iter()
        .chain(
            ["/usr/sbin", "/sbin", "/usr/bin"]
                .into_iter()
                .map(|dir| format!("{dir}/{name}")),
        )
        .find(|path| Path::new(path).exists())
        .unwrap_or_else(|| panic!("{name} (e2fsprogs) must be installed to run seam B tests"))
}

pub(super) fn debugfs(image: &Path, request: &str) -> String {
    let out = Command::new(tool("debugfs"))
        .args(["-R", request])
        .arg(image)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub(super) fn e2fsck_clean(image: &Path) {
    let out = Command::new(tool("e2fsck"))
        .arg("-fn")
        .arg(image)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "e2fsck -fn failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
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
