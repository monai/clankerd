//! Prepare named volumes against the uncovered workload disk, then install
//! volume contents and virtio-fs shares in configuration order.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use clankerd_proto::guest::GuestMount;

use crate::rootdisk::{DiskProvisioning, format_device};

const SUPERBLOCK: u64 = 1024;
const EXT4_MAGIC: u16 = 0xEF53;
const INCOMPAT_64BIT: u32 = 0x80;
/// Bytes at the start of a device that must be zero for it to count as blank.
const BLANK_PROBE: usize = 64 * 1024;

const CONTENTS: &str = "contents";
const STAGING: &str = ".clankerd-seed";

pub(crate) struct PreparedMount<'a> {
    target: &'a str,
    source: MountSource<'a>,
}

enum MountSource<'a> {
    Volume(PathBuf),
    Bind { tag: &'a str, read_only: bool },
}

pub(crate) fn prepare_all<'a>(
    tools: &Path,
    root: &Path,
    private: &Path,
    mounts: &'a [GuestMount],
) -> Result<Vec<PreparedMount<'a>>, String> {
    mounts
        .iter()
        .enumerate()
        .map(|(index, mount)| {
            let (target, source) = match mount {
                GuestMount::Volume {
                    device,
                    size,
                    target,
                    initialize,
                } => {
                    let seed = if *initialize {
                        let (path, exists) = resolve_target(root, target)
                            .map_err(|e| format!("mount target {target}: {e}"))?;
                        exists.then_some(path)
                    } else {
                        None
                    };
                    fs::create_dir_all(private)
                        .map_err(|e| format!("{}: {e}", private.display()))?;
                    let disk = private.join(index.to_string());
                    let contents =
                        prepare_volume(tools, Path::new(device), &disk, *size, seed.as_deref())
                            .map_err(|e| format!("volume {device} at {target}: {e}"))?;
                    (target.as_str(), MountSource::Volume(contents))
                }
                GuestMount::Bind {
                    tag,
                    target,
                    read_only,
                } => (
                    target.as_str(),
                    MountSource::Bind {
                        tag,
                        read_only: *read_only,
                    },
                ),
            };
            Ok(PreparedMount { target, source })
        })
        .collect()
}

pub(crate) fn install_all(root: &Path, mounts: Vec<PreparedMount<'_>>) -> Result<(), String> {
    for mount in mounts {
        // A preceding mount may supply a nested target, but not its seed.
        let install = || -> io::Result<()> {
            let (target, exists) = resolve_target(root, mount.target)?;
            if !exists {
                fs::create_dir_all(&target)?;
            }
            match mount.source {
                MountSource::Volume(contents) => {
                    crate::boot::mount(contents, target, "", libc::MS_BIND, "")
                }
                MountSource::Bind { tag, read_only } => crate::boot::mount(
                    tag,
                    target,
                    "virtiofs",
                    if read_only { libc::MS_RDONLY } else { 0 },
                    "",
                ),
            }
        };
        install().map_err(|e| format!("mount at {}: {e}", mount.target))?;
    }
    Ok(())
}

fn resolve_target(root: &Path, target: &str) -> io::Result<(PathBuf, bool)> {
    let path = crate::workload_environment::resolve_under(root, Path::new(target), true)?;
    if path == root {
        return Err(io::Error::other("cannot mount over the workload root"));
    }
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_dir() => Ok((path, true)),
        Ok(_) => Err(io::Error::other(format!(
            "{} is not a directory",
            path.display()
        ))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((path, false)),
        Err(e) => Err(e),
    }
}

fn prepare_volume(
    tools: &Path,
    device: &Path,
    disk: &Path,
    size: u64,
    seed: Option<&Path>,
) -> Result<PathBuf, String> {
    crate::boot::wait_for_device(device, "volume").map_err(|e| e.to_string())?;
    let formatted = format_if_blank(tools, device)?;
    fs::create_dir(disk).map_err(|e| format!("creating {}: {e}", disk.display()))?;
    crate::boot::mount(device, disk, "ext4", libc::MS_NOATIME, "").map_err(|e| e.to_string())?;
    if formatted {
        fs::create_dir(disk.join(CONTENTS))
            .and_then(|_| File::open(disk)?.sync_all())
            .map_err(|e| format!("creating volume contents: {e}"))?;
        eprintln!("clankerd-guestd: formatted new volume {}", device.display());
    }
    if grow_if_needed(tools, device, size)? {
        eprintln!("clankerd-guestd: grew volume to {size} bytes");
    }
    prepare_contents(disk, seed).map_err(|e| e.to_string())
}

fn prepare_contents(disk: &Path, seed: Option<&Path>) -> io::Result<PathBuf> {
    let contents = disk.join(CONTENTS);
    if !fs::symlink_metadata(&contents)
        .map_err(|e| io::Error::new(e.kind(), format!("volume contents: {e}")))?
        .is_dir()
    {
        return Err(io::Error::other("volume contents is not a directory"));
    }
    if let Some(source) = seed
        && fs::read_dir(&contents)?.next().transpose()?.is_none()
    {
        let parent = File::open(disk)?;
        let staging = disk.join(STAGING);
        fs::create_dir(&staging).map_err(|e| {
            io::Error::new(e.kind(), format!("creating seed staging directory: {e}"))
        })?;
        copy_seed(source, &staging, &mut HashMap::new())?;
        // Make the copy durable before publishing it.
        check_syscall(unsafe { libc::syncfs(parent.as_raw_fd()) })?;
        fs::rename(staging, &contents)?;
        parent.sync_all()?;
    }
    Ok(contents)
}

// BusyBox cp -a drops xattrs and subsecond timestamps.
fn copy_seed(
    source: &Path,
    destination: &Path,
    links: &mut HashMap<(u64, u64), PathBuf>,
) -> io::Result<()> {
    let meta = fs::symlink_metadata(source)?;
    if meta.is_dir() {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let path = destination.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                fs::create_dir(&path)?;
            }
            copy_seed(&entry.path(), &path, links)?;
        }
    } else if meta.is_file() || meta.is_symlink() {
        if meta.nlink() > 1 {
            let key = (meta.dev(), meta.ino());
            if let Some(first) = links.get(&key) {
                return fs::hard_link(first, destination);
            }
            links.insert(key, destination.to_path_buf());
        }
        if meta.is_file() {
            io::copy(
                &mut File::open(source)?,
                &mut File::create_new(destination)?,
            )?;
        } else {
            symlink(fs::read_link(source)?, destination)?;
        }
    } else {
        return Err(io::Error::other(format!(
            "unsupported seed file type: {}",
            source.display()
        )));
    }
    copy_metadata(source, destination, &meta).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("copying metadata for {}: {e}", source.display()),
        )
    })
}

fn copy_metadata(source: &Path, destination: &Path, meta: &Metadata) -> io::Result<()> {
    let src = CString::new(source.as_os_str().as_bytes())?;
    let dst = CString::new(destination.as_os_str().as_bytes())?;
    check_syscall(unsafe { libc::lchown(dst.as_ptr(), meta.uid(), meta.gid()) })?;
    let attrs =
        read_xattrs(|buf, size| unsafe { libc::llistxattr(src.as_ptr(), buf.cast(), size) })?;
    for attr in attrs.split_inclusive(|&c| c == 0) {
        let name = std::ffi::CStr::from_bytes_with_nul(attr).map_err(io::Error::other)?;
        let value = read_xattrs(|buf, size| unsafe {
            libc::lgetxattr(src.as_ptr(), name.as_ptr(), buf, size)
        })?;
        check_syscall(unsafe {
            libc::lsetxattr(
                dst.as_ptr(),
                name.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
            )
        })?;
    }
    if !meta.is_symlink() {
        fs::set_permissions(
            destination,
            fs::Permissions::from_mode(meta.mode() & 0o7777),
        )?;
    }
    let times = [
        libc::timespec {
            tv_sec: meta.atime(),
            tv_nsec: meta.atime_nsec(),
        },
        libc::timespec {
            tv_sec: meta.mtime(),
            tv_nsec: meta.mtime_nsec(),
        },
    ];
    check_syscall(unsafe {
        libc::utimensat(
            libc::AT_FDCWD,
            dst.as_ptr(),
            times.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    })
}

fn read_xattrs(read: impl Fn(*mut libc::c_void, usize) -> libc::ssize_t) -> io::Result<Vec<u8>> {
    let size = read(std::ptr::null_mut(), 0);
    if size < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0; size as usize];
    let len = read(buf.as_mut_ptr().cast(), buf.len());
    if len < 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(len as usize);
    Ok(buf)
}

fn check_syscall(result: libc::c_int) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Formats `device` when it holds nothing; returns whether it did. A device
/// that holds something other than ext4 is refused rather than overwritten.
pub fn format_if_blank(tools: &Path, device: &Path) -> Result<bool, String> {
    if ext4_bytes(device).map_err(|e| e.to_string())?.is_some() {
        return Ok(false);
    }
    if !is_blank(device).map_err(|e| e.to_string())? {
        return Err(format!(
            "{} holds data that is not an ext4 filesystem; refusing to format it",
            device.display()
        ));
    }
    let ctx = DiskProvisioning {
        guest_management_environment_root: Some(tools.to_path_buf()),
        populate_mode: false,
        populated: Default::default(),
        lenient: false,
    };
    format_device(&ctx, device, None, Some("volume")).map_err(|f| f.1)?;
    Ok(true)
}

/// Grows the filesystem on `device` to fill it when it is smaller than `want`
/// bytes; returns whether it did. Fails if the device itself is smaller.
pub fn grow_if_needed(tools: &Path, device: &Path, want: u64) -> Result<bool, String> {
    let Some(fs_bytes) = ext4_bytes(device).map_err(|e| e.to_string())? else {
        return Err(format!("{} has no ext4 filesystem", device.display()));
    };
    if fs_bytes >= want {
        return Ok(false);
    }
    let have = device_bytes(device).map_err(|e| e.to_string())?;
    if have < want {
        return Err(format!(
            "{} is {have} bytes, smaller than the requested {want}",
            device.display()
        ));
    }
    let resize2fs = tools.join("usr/sbin/resize2fs");
    if !resize2fs.exists() {
        return Err(format!(
            "{} not found (the guest management environment must contain usr/sbin/resize2fs)",
            resize2fs.display()
        ));
    }
    let out = Command::new(&resize2fs)
        .arg(device)
        .output()
        .map_err(|e| format!("running {}: {e}", resize2fs.display()))?;
    if !out.status.success() {
        return Err(format!(
            "resize2fs failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(true)
}

/// Size in bytes of the ext4 filesystem on `device`, or `None` if there is no
/// ext4 superblock.
pub fn ext4_bytes(device: &Path) -> io::Result<Option<u64>> {
    let mut f = File::open(device)?;
    f.seek(SeekFrom::Start(SUPERBLOCK))?;
    let mut sb = [0u8; 1024];
    if f.read_exact(&mut sb).is_err() {
        return Ok(None);
    }
    let u16_at = |o: usize| u16::from_le_bytes(sb[o..o + 2].try_into().unwrap());
    let u32_at = |o: usize| u32::from_le_bytes(sb[o..o + 4].try_into().unwrap());
    if u16_at(56) != EXT4_MAGIC {
        return Ok(None);
    }
    let mut blocks = u64::from(u32_at(4));
    if u32_at(96) & INCOMPAT_64BIT != 0 {
        blocks |= u64::from(u32_at(0x150)) << 32;
    }
    let bytes = 1u64
        .checked_shl(u32_at(24))
        .and_then(|size| size.checked_mul(1024))
        .and_then(|size| blocks.checked_mul(size))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "ext4 size exceeds u64"))?;
    Ok(Some(bytes))
}

fn is_blank(device: &Path) -> io::Result<bool> {
    let mut buf = vec![0u8; BLANK_PROBE];
    let n = File::open(device)?.read(&mut buf)?;
    Ok(buf[..n].iter().all(|&b| b == 0))
}

/// Size of a regular file or block device (seeking to the end works for both).
pub fn device_bytes(device: &Path) -> io::Result<u64> {
    File::open(device)?.seek(SeekFrom::End(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;
    use std::os::unix::net::UnixListener;
    use std::time::{Duration, UNIX_EPOCH};

    const MIB: u64 = 1 << 20;

    fn host_tool(name: &str) -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os("CLANKERD_INTERNAL_TEST_TOOLS") {
            let path = Path::new(&dir).join(name);
            return path.exists().then_some(path);
        }
        ["/usr/sbin", "/sbin", "/usr/bin"]
            .iter()
            .map(|d| Path::new(d).join(name))
            .find(|p| p.exists())
    }

    /// A tools directory linking the host's mke2fs and resize2fs (stand-ins
    /// for the static binaries the boot directory ships), or a skip notice.
    fn tools(test: &str) -> Option<tempfile::TempDir> {
        let dir = tempfile::tempdir().unwrap();
        for name in ["mke2fs", "resize2fs"] {
            let Some(src) = host_tool(name) else {
                eprintln!("\nSKIPPED {test}: {name} (e2fsprogs) is not installed");
                return None;
            };
            let relative = if name == "mke2fs" {
                "sbin/mke2fs"
            } else {
                "usr/sbin/resize2fs"
            };
            let destination = dir.path().join(relative);
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            symlink(src, destination).unwrap();
        }
        Some(dir)
    }

    fn sparse(dir: &Path, size: u64) -> PathBuf {
        let path = dir.join("vol.ext4");
        File::create(&path).unwrap().set_len(size).unwrap();
        path
    }

    fn set_len(path: &Path, size: u64) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(size)
            .unwrap();
    }

    #[test]
    fn malformed_ext4_sizes_are_rejected_without_overflow() {
        for (shift, blocks, expected) in [
            (0, 2, Some(2048)),
            (2, 2, Some(8192)),
            (53, 1, Some(1u64 << 63)),
            (54, 1, None),
            (64, 1, None),
            (u32::MAX, 1, None),
            (0, u64::MAX, None),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("superblock");
            let mut bytes = vec![0u8; 2048];
            let sb = &mut bytes[1024..];
            sb[56..58].copy_from_slice(&EXT4_MAGIC.to_le_bytes());
            sb[4..8].copy_from_slice(&(blocks as u32).to_le_bytes());
            sb[0x150..0x154].copy_from_slice(&((blocks >> 32) as u32).to_le_bytes());
            sb[96..100].copy_from_slice(&INCOMPAT_64BIT.to_le_bytes());
            sb[24..28].copy_from_slice(&shift.to_le_bytes());
            fs::write(&path, bytes).unwrap();
            match expected {
                Some(size) => assert_eq!(ext4_bytes(&path).unwrap(), Some(size)),
                None => assert_eq!(
                    ext4_bytes(&path).unwrap_err().kind(),
                    io::ErrorKind::InvalidData
                ),
            }
        }
    }

    #[test]
    fn a_blank_volume_file_is_formatted_once() {
        let Some(tools) = tools("a_blank_volume_file_is_formatted_once") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let vol = sparse(dir.path(), 16 * MIB);
        assert_eq!(ext4_bytes(&vol).unwrap(), None);

        assert!(format_if_blank(tools.path(), &vol).unwrap());
        assert_eq!(ext4_bytes(&vol).unwrap(), Some(16 * MIB));
        assert!(!format_if_blank(tools.path(), &vol).unwrap());
    }

    #[test]
    fn a_device_holding_foreign_data_is_never_formatted() {
        let Some(tools) = tools("a_device_holding_foreign_data_is_never_formatted") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let vol = sparse(dir.path(), 4 * MIB);
        fs::write(&vol, vec![7u8; 4096]).unwrap();
        let err = format_if_blank(tools.path(), &vol).unwrap_err();
        assert!(err.contains("not an ext4"), "{err}");
        assert_eq!(fs::read(&vol).unwrap()[0], 7);
    }

    #[test]
    fn a_larger_device_grows_the_filesystem() {
        let Some(tools) = tools("a_larger_device_grows_the_filesystem") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let vol = sparse(dir.path(), 16 * MIB);
        format_if_blank(tools.path(), &vol).unwrap();

        assert!(!grow_if_needed(tools.path(), &vol, 16 * MIB).unwrap());

        set_len(&vol, 48 * MIB);
        assert!(grow_if_needed(tools.path(), &vol, 48 * MIB).unwrap());
        assert_eq!(ext4_bytes(&vol).unwrap(), Some(48 * MIB));
        assert!(!grow_if_needed(tools.path(), &vol, 48 * MIB).unwrap());
    }

    #[test]
    fn growing_beyond_the_device_is_an_error() {
        let Some(tools) = tools("growing_beyond_the_device_is_an_error") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let vol = sparse(dir.path(), 16 * MIB);
        format_if_blank(tools.path(), &vol).unwrap();
        let err = grow_if_needed(tools.path(), &vol, 64 * MIB).unwrap_err();
        assert!(err.contains("smaller than the requested"), "{err}");
    }

    #[test]
    fn seeding_preserves_directory_and_file_metadata_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let disk = dir.path().join("disk");
        let source = dir.path().join("source");
        fs::create_dir_all(disk.join("lost+found")).unwrap();
        fs::create_dir(disk.join(CONTENTS)).unwrap();
        fs::create_dir(&source).unwrap();
        let file = source.join(".hidden");
        fs::write(&file, b"seeded").unwrap();
        fs::hard_link(&file, source.join("hardlink")).unwrap();
        symlink("/not/present", source.join("link")).unwrap();
        let attr = c"user.seed-test";
        let src_path = CString::new(file.as_os_str().as_bytes()).unwrap();
        let value = b"extended";
        check_syscall(unsafe {
            libc::lsetxattr(
                src_path.as_ptr(),
                attr.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
            )
        })
        .unwrap();
        let time = UNIX_EPOCH + Duration::new(1_234_567, 987_654_321);
        for (path, mode) in [(&source, 0o750), (&file, 0o640)] {
            if is_root() {
                std::os::unix::fs::chown(path, Some(1234), Some(2345)).unwrap();
            }
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
            File::open(path)
                .unwrap()
                .set_times(FileTimes::new().set_modified(time))
                .unwrap();
        }

        let contents = prepare_contents(&disk, Some(&source)).unwrap();
        assert_eq!(fs::read(contents.join(".hidden")).unwrap(), b"seeded");
        assert_eq!(
            fs::read_link(contents.join("link")).unwrap(),
            Path::new("/not/present")
        );
        assert!(!contents.join("lost+found").exists());
        for (original, copied) in [(source, contents.clone()), (file, contents.join(".hidden"))] {
            let original = fs::metadata(original).unwrap();
            let copied = fs::metadata(copied).unwrap();
            assert_eq!(original.mode(), copied.mode());
            assert_eq!(
                (original.uid(), original.gid()),
                (copied.uid(), copied.gid())
            );
            assert_eq!(copied.modified().unwrap(), time);
        }
        assert_eq!(
            fs::metadata(contents.join("hardlink")).unwrap().ino(),
            fs::metadata(contents.join(".hidden")).unwrap().ino()
        );
        let dst_path = CString::new(contents.join(".hidden").as_os_str().as_bytes()).unwrap();
        assert_eq!(
            read_xattrs(|buf, size| unsafe {
                libc::lgetxattr(dst_path.as_ptr(), attr.as_ptr(), buf, size)
            })
            .unwrap(),
            value
        );
    }

    #[test]
    fn missing_source_leaves_contents_empty_and_existing_data_blocks_copy() {
        let disk = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        fs::create_dir(disk.path().join(CONTENTS)).unwrap();
        fs::write(source.path().join("seed"), b"new").unwrap();
        let contents = prepare_contents(disk.path(), None).unwrap();
        assert_eq!(fs::read_dir(&contents).unwrap().count(), 0);
        fs::write(contents.join("keep"), b"old").unwrap();
        assert_eq!(
            prepare_contents(disk.path(), Some(source.path())).unwrap(),
            contents
        );
        assert_eq!(fs::read(contents.join("keep")).unwrap(), b"old");
        assert!(!contents.join("seed").exists());
        fs::remove_file(contents.join("keep")).unwrap();
        prepare_contents(disk.path(), None).unwrap();
        assert_eq!(fs::read_dir(&contents).unwrap().count(), 0);
    }

    #[test]
    fn failed_seed_is_not_published_and_a_leftover_stage_is_rejected() {
        let disk = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        fs::create_dir(disk.path().join(CONTENTS)).unwrap();
        fs::write(source.path().join("data"), b"never published").unwrap();
        let nested = source.path().join("nested");
        fs::create_dir(&nested).unwrap();
        let _sock = UnixListener::bind(nested.join("socket")).unwrap();
        assert!(prepare_contents(disk.path(), Some(source.path())).is_err());
        assert_eq!(fs::read_dir(disk.path().join(CONTENTS)).unwrap().count(), 0);
        assert_eq!(
            prepare_contents(disk.path(), Some(source.path()))
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists,
        );
    }

    #[test]
    fn volume_layout_never_hides_unrecognized_data_or_follows_links() {
        let disk = tempfile::tempdir().unwrap();
        fs::write(disk.path().join("legacy"), b"keep").unwrap();
        assert!(prepare_contents(disk.path(), None).is_err());
        assert!(!disk.path().join(CONTENTS).exists());
        fs::remove_file(disk.path().join("legacy")).unwrap();
        symlink(disk.path(), disk.path().join(CONTENTS)).unwrap();
        assert!(prepare_contents(disk.path(), None).is_err());
    }

    #[test]
    fn an_invalid_seed_target_fails_before_preparing_its_device() {
        let root = tempfile::tempdir().unwrap();
        let private = root.path().join("not-created");
        fs::write(root.path().join("file"), b"not a mount point").unwrap();
        symlink("/", root.path().join("root-alias")).unwrap();
        for target in ["/file", "/root-alias"] {
            let mounts = [GuestMount::Volume {
                device: "/no-device".into(),
                target: target.into(),
                size: 16 * MIB,
                initialize: true,
            }];
            let Err(error) = prepare_all(Path::new("/"), root.path(), &private, &mounts) else {
                panic!("accepted {target}");
            };
            assert!(
                error.starts_with(&format!("mount target {target}:")),
                "{error}"
            );
            assert!(!private.exists());
        }
    }

    #[test]
    fn bind_targets_are_not_checked_in_the_uncovered_view() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("would-be-overlaid"),
            b"not a directory yet",
        )
        .unwrap();
        let mounts = [GuestMount::Bind {
            tag: "not-used".into(),
            target: "/would-be-overlaid".into(),
            read_only: true,
        }];
        let private = root.path().join("not-created");
        assert!(prepare_all(Path::new("/"), root.path(), &private, &mounts).is_ok());
        assert!(!private.exists());
    }

    fn is_root() -> bool {
        unsafe { libc::geteuid() == 0 }
    }

    #[test]
    fn ext4_nested_mounts_seed_from_uncovered_root_and_keep_final_order() {
        let name = "ext4_nested_mounts_seed_from_uncovered_root_and_keep_final_order";
        let Some(tools) = tools(name) else { return };
        if !is_root() || !Path::new("/dev/loop-control").exists() {
            eprintln!(
                "\nSKIPPED {name}: needs root, loop devices and mount permissions (run: sudo -E cargo test -p clankerd-guestd --bin clankerd-guestd volume)"
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let vol = sparse(dir.path(), 16 * MIB);
        let root = dir.path().join("workload");
        let target = root.join("parent");
        let child_target = target.join("child");
        fs::create_dir_all(&child_target).unwrap();
        fs::write(child_target.join("data"), b"uncovered").unwrap();
        symlink("/parent/child", root.join("alias")).unwrap();
        let umount = |t: &Path| {
            let c = CString::new(t.as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe { libc::umount2(c.as_ptr(), 0) }, 0);
        };
        let volume = |device: &Path, target: &str, size, initialize| GuestMount::Volume {
            device: device.to_str().unwrap().into(),
            target: target.into(),
            size,
            initialize,
        };

        let loop1 = crate::rootdisk::LoopDevice::attach(&vol).unwrap();
        let first = dir.path().join("first");
        let mounts = [volume(&loop1.path, "/parent", 16 * MIB, true)];
        let prepared = prepare_all(tools.path(), &root, &first, &mounts).unwrap();
        assert!(first.join("0/lost+found").is_dir());
        install_all(&root, prepared).unwrap();
        assert!(!target.join("lost+found").exists());
        assert_eq!(fs::read(child_target.join("data")).unwrap(), b"uncovered");
        fs::write(child_target.join("data"), b"parent volume").unwrap();
        umount(&target);
        umount(&first.join("0"));
        drop(loop1);

        set_len(&vol, 48 * MIB);
        let loop2 = crate::rootdisk::LoopDevice::attach(&vol).unwrap();
        let child_disk = dir.path().join("child.ext4");
        File::create(&child_disk)
            .unwrap()
            .set_len(16 * MIB)
            .unwrap();
        let child = crate::rootdisk::LoopDevice::attach(&child_disk).unwrap();
        let second = dir.path().join("second");
        let mounts = [
            volume(&loop2.path, "/parent", 48 * MIB, false),
            volume(&child.path, "/alias", 16 * MIB, true),
        ];
        let prepared = prepare_all(tools.path(), &root, &second, &mounts).unwrap();
        install_all(&root, prepared).unwrap();
        assert_eq!(fs::read(child_target.join("data")).unwrap(), b"uncovered");
        assert_eq!(ext4_bytes(&loop2.path).unwrap(), Some(48 * MIB));
        umount(&child_target);
        assert_eq!(
            fs::read(child_target.join("data")).unwrap(),
            b"parent volume"
        );
        umount(&target);
        umount(&second.join("1"));
        umount(&second.join("0"));
    }
}
