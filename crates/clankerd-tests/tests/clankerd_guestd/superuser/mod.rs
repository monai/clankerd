use crate::clankerd_guestd::common::tarbuild::{Meta, Tb};
use crate::clankerd_guestd::common::{Guestd, boot_dir_with_mke2fs};
use crate::clankerd_guestd::seam_b::{debugfs, e2fsck_clean, lstat, unpack_ok, xattr_get};

use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};

use clankerd_proto::rootdisk::{METHOD_POPULATE_DISK, PopulateDisk};

fn dev_major(dev: u64) -> u64 {
    ((dev >> 32) & 0xffff_f000) | ((dev >> 8) & 0xfff)
}

fn dev_minor(dev: u64) -> u64 {
    ((dev >> 12) & 0xffff_ff00) | (dev & 0xff)
}

#[test]
fn root_owners_devices_setuid_and_file_capabilities_are_reproduced() {
    test_support::require_superuser("test-end-to-end-superuser");
    let cap: Vec<u8> = [
        &0x0200_0001u32.to_le_bytes()[..],
        &0x0000_2000u32.to_le_bytes(),
        &0u32.to_le_bytes(),
        &0u32.to_le_bytes(),
        &0u32.to_le_bytes(),
    ]
    .concat();
    let tar = Tb::new()
        .file(
            "usr/bin/ping",
            b"elf",
            Meta::default()
                .mode(0o4755)
                .owner(0, 0)
                .pax("SCHILY.xattr.security.capability", &cap),
        )
        .file(
            "home/a/f",
            b"x",
            Meta::default().mode(0o600).owner(1001, 2002),
        )
        .file(
            "big",
            b"x",
            Meta::default()
                .pax("uid", b"4000000000")
                .pax("gid", b"4000000001"),
        )
        .device(
            "dev/null",
            false,
            1,
            3,
            Meta::default().mode(0o666).owner(0, 0),
        )
        .device(
            "dev/loop0",
            true,
            7,
            0,
            Meta::default().mode(0o660).owner(0, 6),
        )
        .dir("home/a", Meta::default().mode(0o700).owner(1001, 2002))
        .finish();
    let dir = unpack_ok(&tar);
    let root = dir.path();

    let ping = lstat(root, "usr/bin/ping");
    assert_eq!((ping.uid(), ping.gid()), (0, 0));
    assert_eq!(ping.permissions().mode() & 0o7777, 0o4755);
    assert_eq!(
        xattr_get(&root.join("usr/bin/ping"), "security.capability").unwrap(),
        cap
    );

    let f = lstat(root, "home/a/f");
    assert_eq!((f.uid(), f.gid()), (1001, 2002));
    let d = lstat(root, "home/a");
    assert_eq!((d.uid(), d.gid()), (1001, 2002));
    assert_eq!(d.permissions().mode() & 0o7777, 0o700);
    let big = lstat(root, "big");
    assert_eq!((big.uid(), big.gid()), (4_000_000_000, 4_000_000_001));

    let null = lstat(root, "dev/null");
    assert!(null.file_type().is_char_device());
    assert_eq!((dev_major(null.rdev()), dev_minor(null.rdev())), (1, 3));
    let loop0 = lstat(root, "dev/loop0");
    assert!(loop0.file_type().is_block_device());
    assert_eq!((dev_major(loop0.rdev()), dev_minor(loop0.rdev())), (7, 0));
    assert_eq!(loop0.gid(), 6);
}

#[test]
fn populate_disk_formats_mounts_unpacks_and_leaves_a_clean_image() {
    test_support::require_superuser("test-end-to-end-superuser");
    let tar = Tb::new()
        .dir("etc/", Meta::default().mode(0o755).owner(0, 0))
        .file(
            "etc/shadow",
            b"secret",
            Meta::default().mode(0o640).owner(0, 42),
        )
        .symlink("etc/alias", "shadow", Meta::default().owner(0, 0))
        .device(
            "dev/null",
            false,
            1,
            3,
            Meta::default().mode(0o666).owner(0, 0),
        )
        .finish();
    let boot = boot_dir_with_mke2fs();
    let guestd = Guestd::spawn(boot.path());
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("root.ext4");
    fs::File::create(&image).unwrap();

    let reply = guestd.call_with_stream(
        METHOD_POPULATE_DISK,
        &PopulateDisk {
            device: image.to_str().unwrap().into(),
            size: Some(64 << 20),
        },
        &mut &tar[..],
    );
    assert_eq!(reply.error, None, "{:?}", reply.parameters);
    e2fsck_clean(&image);

    let stat = debugfs(&image, "stat /etc/shadow");
    assert!(stat.contains("Mode:  0640"), "{stat}");
    assert!(stat.contains("User:     0   Group:    42"), "{stat}");
    assert!(stat.contains("Size: 6"), "{stat}");
    let link = debugfs(&image, "stat /etc/alias");
    assert!(link.contains("Type: symlink"), "{link}");
    assert!(link.contains("Fast link dest: \"shadow\""), "{link}");
    let null = debugfs(&image, "stat /dev/null");
    assert!(null.contains("Type: character special"), "{null}");
    assert!(null.contains("Device major/minor number: 01:03"), "{null}");
}
