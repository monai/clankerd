//! Root disks: building the cached base disk of an OCI image and cloning
//! it per machine.
//!
//! The host never formats or unpacks anything itself. A [`BaseDiskPopulator`] boots
//! clankerd-guestd against a blank disk (a *population boot*), streams it the
//! merged tar over the protocol and lets guestd format the disk with the
//! packaged mke2fs and unpack the tar with real Linux semantics.
//!
//! * [`InternalLocalGuestdPopulator`]: the Linux stand-in; guestd runs as a local
//!   process (as root, since it mounts) with a unix socket for vsock.
//! * The libkrun-backed populator arrives with the VMM ticket.

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use clankerd_proto::rootdisk::{
    METHOD_FINISH_POPULATION, METHOD_POPULATE_DISK, PopulateDisk, write_tar_stream,
};
use clankerd_proto::varlink::{self, Call, Reply};

use crate::error::{Error, Result};
use crate::images::{ImageInfo, ImageStore};
use crate::merge::merge_layers;

/// Turns a blank disk file into a formatted, populated ext4 base disk.
pub trait BaseDiskPopulator: Send + Sync {
    /// Whether a cached disk can be reused; false rebuilds it from the image.
    fn cached_disk_valid(&self, _base_disk: &Path) -> Result<bool> {
        Ok(true)
    }
    /// `base_disk` is an existing (empty) file; the populator makes it `size` bytes,
    /// formats it and unpacks the tar read from `tar` onto it.
    fn populate(&self, base_disk: &Path, size: u64, tar: &mut dyn Read) -> Result<()>;
}

/// Internal: for clankerd's own tests. Not supported. Runs guestd as a local process in `--populate` mode. Needs root (mount).
#[derive(Debug, Clone)]
pub struct InternalLocalGuestdPopulator {
    guestd: PathBuf,
    boot_dir: PathBuf,
}

impl InternalLocalGuestdPopulator {
    /// `boot_dir` holds the packaged e2fsprogs binaries (mke2fs).
    pub fn new(guestd: impl Into<PathBuf>, boot_dir: impl Into<PathBuf>) -> Self {
        InternalLocalGuestdPopulator {
            guestd: guestd.into(),
            boot_dir: boot_dir.into(),
        }
    }
}

impl BaseDiskPopulator for InternalLocalGuestdPopulator {
    fn populate(&self, base_disk: &Path, size: u64, tar: &mut dyn Read) -> Result<()> {
        if unsafe { libc::geteuid() } != 0 {
            return Err(Error::unavailable(
                "populating a root disk locally needs root (guestd mounts the disk); \
                 run as root or use a VM backend",
            ));
        }
        let dir = tempfile::Builder::new().prefix("clankerd-pop").tempdir()?;
        let socket = dir.path().join("guest.sock");
        let listener = UnixListener::bind(&socket)?;
        let fd = listener.as_raw_fd();
        let mut cmd = Command::new(&self.guestd);
        cmd.arg("--populate")
            .arg("--guest-management-environment-root")
            .arg(&self.boot_dir)
            .env("LISTEN_FDS", "1")
            .stdin(Stdio::null());
        unsafe {
            cmd.pre_exec(move || {
                if fd == 3 {
                    let flags = libc::fcntl(3, libc::F_GETFD);
                    libc::fcntl(3, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
                } else if libc::dup2(fd, 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn().map_err(|e| {
            Error::unavailable(format!("cannot start {}: {e}", self.guestd.display()))
        })?;
        let result = populate_over(&socket, base_disk, size, tar);
        if result.is_err() {
            let _ = child.kill();
        }
        let _ = child.wait();
        result
    }
}

/// Frames the tar, reads the reply, then acknowledges it on a new connection.
pub(crate) fn populate_over(
    socket: &Path,
    base_disk: &Path,
    size: u64,
    tar: &mut dyn Read,
) -> Result<()> {
    let mut conn = UnixStream::connect(socket)?;
    varlink::write(
        &mut conn,
        &Call {
            method: METHOD_POPULATE_DISK.into(),
            parameters: serde_json::to_value(PopulateDisk {
                device: base_disk.to_string_lossy().into_owned(),
                size: Some(size),
            })?,
            more: false,
            upgrade: false,
        },
    )?;
    let stream_result = write_tar_stream(tar, &mut conn);
    if let Err(e) = &stream_result
        && !matches!(
            e.kind(),
            std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
        )
    {
        return Err(Error::system(format!("streaming the root disk tar: {e}")));
    }
    let reply: Reply = varlink::read(&mut BufReader::new(conn))?
        .ok_or_else(|| Error::unavailable("guestd closed the connection without replying"))?;
    crate::error::varlink_result(reply, |name| match name {
        clankerd_proto::guest::ERROR_INVALID_PARAMETER => crate::ErrorKind::InvalidParameter,
        _ => crate::ErrorKind::System,
    })?;
    stream_result?;
    let mut acknowledgment = UnixStream::connect(socket)?;
    varlink::write(
        &mut acknowledgment,
        &Call {
            method: METHOD_FINISH_POPULATION.into(),
            parameters: serde_json::json!({}),
            more: false,
            upgrade: false,
        },
    )?;
    Ok(())
}

/// Root disk size for a merged tar of `tar_len` bytes: room for the contents,
/// ext4 overhead and some headroom. The disk is sparse, so this costs nothing
/// until it is used.
pub(crate) fn base_disk_size(tar_len: u64) -> u64 {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    (tar_len + tar_len / 2 + GIB).div_ceil(MIB) * MIB
}

/// Returns the cached base disk of `image`, building it first if missing.
/// The returned flag says whether this call built it.
pub(crate) fn ensure_base_disk(
    store: &ImageStore,
    populator: &dyn BaseDiskPopulator,
    image: &ImageInfo,
) -> Result<(PathBuf, bool)> {
    let base = store.base_disk_path(&image.id);
    if base.exists() && populator.cached_disk_valid(&base)? {
        return Ok((base, false));
    }
    let scratch = store.tmp_dir();
    let tag = format!(
        "{}.{}",
        crate::digest::hex_of(&image.id),
        std::process::id()
    );
    let tar_path = scratch.join(format!("{tag}.tar"));
    let part = scratch.join(format!("{tag}.ext4"));
    let built = (|| -> Result<()> {
        merge_layers(store, image, &tar_path)?;
        let tar_len = fs::metadata(&tar_path)?.len();
        File::create(&part)?;
        populator.populate(&part, base_disk_size(tar_len), &mut File::open(&tar_path)?)?;
        remove_tree(&base);
        fs::rename(&part, &base)?;
        Ok(())
    })();
    let _ = fs::remove_file(&tar_path);
    remove_tree(&part);
    built?;
    Ok((base, true))
}

pub(crate) const ROOT_DISK_CAPACITY: &str = "root-disk-capacity";

/// Backing-file EOF can shrink when the VMM discards a zero tail; disk capacity cannot.
pub(crate) fn restore_root_capacity(disk: &Path, dir: &Path) -> Result<()> {
    let actual = fs::metadata(disk)?.len();
    let record = dir.join(ROOT_DISK_CAPACITY);
    let expected = match fs::read(&record) {
        Ok(bytes) => serde_json::from_slice::<u64>(&bytes)?.max(actual),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => actual,
        Err(e) => return Err(e.into()),
    };
    crate::store::write_atomic(&record, &serde_json::to_vec(&expected)?)?;
    if actual < expected {
        File::options().write(true).open(disk)?.set_len(expected)?;
    }
    Ok(())
}

pub(crate) fn ext4_capacity(disk: &Path) -> Result<u64> {
    use std::io::{Seek, SeekFrom};
    let mut file = File::open(disk)?;
    file.seek(SeekFrom::Start(1024))?;
    let mut superblock = [0u8; 1024];
    file.read_exact(&mut superblock)?;
    if superblock[56..58] != [0x53, 0xef] {
        return Err(Error::system("disk has no ext4 superblock"));
    }
    let word = |offset| u32::from_le_bytes(superblock[offset..offset + 4].try_into().unwrap());
    let mut blocks = u64::from(word(4));
    if word(96) & 0x80 != 0 {
        blocks |= u64::from(word(336)) << 32;
    }
    let block_size = 1024u64
        .checked_shl(word(24))
        .filter(|n| *n <= 65536)
        .ok_or_else(|| Error::system("invalid ext4 block size"))?;
    blocks
        .checked_mul(block_size)
        .filter(|n| *n > 0)
        .ok_or_else(|| Error::system("invalid ext4 disk capacity"))
}

pub(crate) fn remove_tree(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            let _ = fs::remove_dir_all(path);
        }
        Ok(_) => {
            let _ = fs::remove_file(path);
        }
        Err(_) => {}
    }
}

/// Copy-on-write clone where the filesystem has one (APFS `clonefile`, reflink
/// on btrfs/xfs), otherwise a sparse-preserving copy. A directory source
/// (the internal fake's root disk) is copied recursively, preserving
/// symlinks and modes.
pub(crate) fn clone_file(src: &Path, dst: &Path) -> Result<()> {
    if fs::symlink_metadata(src)?.is_dir() {
        return clone_dir(src, dst);
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let (s, d) = (
            std::ffi::CString::new(src.as_os_str().as_bytes()).map_err(std::io::Error::other)?,
            std::ffi::CString::new(dst.as_os_str().as_bytes()).map_err(std::io::Error::other)?,
        );
        if unsafe { libc::clonefile(s.as_ptr(), d.as_ptr(), 0) } == 0 {
            return Ok(());
        }
    }
    let input = File::open(src)?;
    let output = File::create(dst)?;
    #[cfg(target_os = "linux")]
    {
        const FICLONE: libc::Ioctl = 0x4004_9409 as libc::Ioctl;
        if unsafe { libc::ioctl(output.as_raw_fd(), FICLONE, input.as_raw_fd()) } == 0 {
            return Ok(());
        }
    }
    sparse_copy(&input, &output)?;
    Ok(())
}

fn clone_dir(src: &Path, dst: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if dst.exists() {
        remove_tree(dst);
    }
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&from)?;
        if meta.is_dir() {
            clone_dir(&from, &to)?;
        } else if meta.file_type().is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(&from)?, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    let mode = fs::symlink_metadata(src)?.permissions().mode() & 0o7777;
    fs::set_permissions(dst, fs::Permissions::from_mode(mode))?;
    Ok(())
}

fn sparse_copy(input: &File, output: &File) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    let len = input.metadata()?.len();
    output.set_len(len)?;
    let (ifd, mut pos) = (input.as_raw_fd(), 0i64);
    let mut buf = vec![0u8; 1 << 20];
    while (pos as u64) < len {
        let data = unsafe { libc::lseek(ifd, pos, libc::SEEK_DATA) };
        if data < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENXIO) {
                break;
            }
            return Err(std::io::Error::last_os_error());
        }
        let hole = unsafe { libc::lseek(ifd, data, libc::SEEK_HOLE) };
        let end = if hole < 0 { len as i64 } else { hole };
        let mut at = data;
        while at < end {
            let want = ((end - at) as usize).min(buf.len());
            let n = input.read_at(&mut buf[..want], at as u64)?;
            if n == 0 {
                break;
            }
            output.write_all_at(&buf[..n], at as u64)?;
            at += n as i64;
        }
        pos = end;
    }
    Ok(())
}
