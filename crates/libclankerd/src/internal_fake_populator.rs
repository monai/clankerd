//! Internal: for clankerd's own tests. Not supported. The fake [`BaseDiskPopulator`]: the root disk is a plain
//! directory filled by unpacking the merged image tar on the host.
//!
//! Files are unpacked but never executed. Ownership and device nodes are
//! best-effort on a host filesystem that may not permit them (APFS as a
//! non-root user): a device node that cannot be made becomes an empty
//! regular file instead of failing the whole population. A case-insensitive
//! name clash is an error naming both entries, never a silent overwrite.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};

use clankerd_proto::rootdisk::UnpackSummary;
use tar::{Archive, Entry, EntryType};

use crate::error::{Error, Result};
use crate::rootdisk::BaseDiskPopulator;

/// Internal: for clankerd's own tests. Not supported. Populates a root disk as a plain directory by unpacking the merged image tar into it.
#[derive(Debug)]
pub struct InternalFakePopulator;

impl InternalFakePopulator {
    /// Internal: for clankerd's own tests. Not supported. Creates a fake populator.
    pub fn new() -> Self {
        Self
    }
}

impl Default for InternalFakePopulator {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseDiskPopulator for InternalFakePopulator {
    fn cached_disk_valid(&self, base_disk: &Path) -> Result<bool> {
        Ok(base_disk.is_dir())
    }

    fn populate(&self, base_disk: &Path, _size: u64, tar: &mut dyn Read) -> Result<()> {
        // `ensure_base_disk` pre-creates `base_disk` as an empty file.
        match fs::symlink_metadata(base_disk) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(base_disk)?,
            Ok(_) => fs::remove_file(base_disk)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        fs::create_dir_all(base_disk)?;
        unpack(tar, base_disk)?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Meta {
    mode: u32,
    uid: u32,
    gid: u32,
}

fn unpack<R: Read>(reader: R, target: &Path) -> Result<UnpackSummary> {
    let mut u = Unpacker {
        target: target.to_path_buf(),
        folded: HashMap::new(),
        dir_meta: Vec::new(),
        summary: UnpackSummary::default(),
    };
    let mut archive = Archive::new(reader);
    for entry in archive.entries()? {
        let entry = entry?;
        let name = entry.path_bytes().to_vec();
        let name_lossy = String::from_utf8_lossy(&name).into_owned();
        if let Err(e) = u.entry(entry) {
            return Err(Error::system(format!("{name_lossy}: {e}")));
        }
    }
    u.finish()?;
    Ok(u.summary)
}

struct Unpacker {
    target: PathBuf,
    folded: HashMap<String, String>,
    dir_meta: Vec<(PathBuf, Meta)>,
    summary: UnpackSummary,
}

impl Unpacker {
    fn entry<R: Read>(&mut self, mut entry: Entry<'_, R>) -> io::Result<()> {
        let ty = entry.header().entry_type();
        match ty {
            EntryType::XGlobalHeader | EntryType::XHeader => return Ok(()),
            EntryType::GNUSparse => return Err(io::Error::other("sparse tar entries unsupported")),
            _ => {}
        }
        let rel = normalize(&entry.path_bytes())?;
        let meta = read_meta(entry.header())?;
        if rel.as_os_str().is_empty() {
            if ty.is_dir() {
                self.remember_dir(rel, meta);
            }
            return Ok(());
        }
        self.check_case(&rel)?;
        self.folded
            .entry(rel.to_string_lossy().to_lowercase())
            .or_insert_with(|| rel.to_string_lossy().into_owned());
        self.ensure_parent(&rel)?;
        let abs = self.target.join(&rel);

        match ty {
            EntryType::Directory => {
                match fs::symlink_metadata(&abs) {
                    Ok(m) if m.is_dir() => {}
                    Ok(_) => {
                        remove_path(&abs)?;
                        fs::create_dir(&abs)?;
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(&abs)?,
                    Err(e) => return Err(e),
                }
                self.remember_dir(rel, meta);
            }
            EntryType::Regular | EntryType::Continuous => {
                remove_path(&abs)?;
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&abs)?;
                self.summary.bytes += io::copy(&mut entry, &mut file)?;
                drop(file);
                apply(&abs, &meta)?;
            }
            EntryType::Symlink => {
                let link = entry
                    .link_name_bytes()
                    .ok_or_else(|| io::Error::other("symlink without target"))?;
                remove_path(&abs)?;
                symlink(OsStr::from_bytes(&link), &abs)?;
                apply(&abs, &meta)?;
            }
            EntryType::Link => {
                let link = entry
                    .link_name_bytes()
                    .ok_or_else(|| io::Error::other("hardlink without target"))?;
                let target_rel = normalize(&link)?;
                let from = self.target.join(&target_rel);
                remove_path(&abs)?;
                let (from_c, to_c) = (cstr(&from)?, cstr(&abs)?);
                check(unsafe { libc::link(from_c.as_ptr(), to_c.as_ptr()) })?;
            }
            EntryType::Char | EntryType::Block | EntryType::Fifo => {
                remove_path(&abs)?;
                let (kind, dev) = match ty {
                    EntryType::Fifo => (libc::S_IFIFO, 0),
                    _ => {
                        let major = entry.header().device_major()?.unwrap_or(0);
                        let minor = entry.header().device_minor()?.unwrap_or(0);
                        let kind = if ty == EntryType::Char {
                            libc::S_IFCHR
                        } else {
                            libc::S_IFBLK
                        };
                        #[cfg(target_os = "macos")]
                        let dev = libc::makedev(major as i32, minor as i32);
                        #[cfg(not(target_os = "macos"))]
                        let dev = libc::makedev(major, minor);
                        (kind, dev)
                    }
                };
                let path = cstr(&abs)?;
                match check(unsafe { libc::mknod(path.as_ptr(), kind | 0o600, dev) }) {
                    Ok(()) => apply(&abs, &meta)?,
                    // APFS as a non-root user may refuse device nodes; a
                    // placeholder file keeps the tree complete.
                    Err(e) if e.raw_os_error() == Some(libc::EPERM) => {
                        File::create_new(&abs)?;
                        apply(&abs, &meta)?;
                    }
                    Err(e) => return Err(e),
                }
            }
            other => {
                return Err(io::Error::other(format!(
                    "unsupported tar entry type {other:?}"
                )));
            }
        }
        self.summary.entries += 1;
        Ok(())
    }

    fn check_case(&self, rel: &Path) -> io::Result<()> {
        let folded = rel.to_string_lossy().to_lowercase();
        if let Some(previous) = self.folded.get(&folded)
            && *previous != rel.to_string_lossy()
        {
            return Err(io::Error::other(format!(
                "case-insensitive name clash: {previous} and {}",
                rel.display()
            )));
        }
        Ok(())
    }

    fn remember_dir(&mut self, rel: PathBuf, meta: Meta) {
        self.folded
            .entry(rel.to_string_lossy().to_lowercase())
            .or_insert_with(|| rel.to_string_lossy().into_owned());
        if !self.dir_meta.iter().any(|(p, _)| *p == rel) {
            self.dir_meta.push((rel, meta));
        }
    }

    fn ensure_parent(&mut self, rel: &Path) -> io::Result<()> {
        let Some(parent) = rel.parent() else {
            return Ok(());
        };
        if parent.as_os_str().is_empty() {
            return Ok(());
        }
        let mut cur = PathBuf::new();
        for comp in parent.components() {
            cur.push(comp);
            let abs = self.target.join(&cur);
            match fs::symlink_metadata(&abs) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => {
                    return Err(io::Error::other(format!(
                        "{} is not a directory (refusing to follow it)",
                        cur.display()
                    )));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(&abs)?,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        // Deepest first, so restrictive modes do not block later entries.
        self.dir_meta
            .sort_by_key(|(p, _)| std::cmp::Reverse(p.components().count()));
        for (rel, meta) in self.dir_meta.drain(..) {
            apply(&self.target.join(&rel), &meta)?;
        }
        Ok(())
    }
}

fn normalize(bytes: &[u8]) -> io::Result<PathBuf> {
    let mut out = PathBuf::new();
    for component in Path::new(OsStr::from_bytes(bytes)).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            other => {
                return Err(io::Error::other(format!("unsafe tar entry path {other:?}")));
            }
        }
    }
    Ok(out)
}

fn read_meta(header: &tar::Header) -> io::Result<Meta> {
    Ok(Meta {
        mode: header.mode().unwrap_or(0o644),
        uid: header.uid().unwrap_or(0) as u32,
        gid: header.gid().unwrap_or(0) as u32,
    })
}

fn apply(abs: &Path, meta: &Meta) -> io::Result<()> {
    // Ownership is best-effort: a non-root host cannot chown to other users.
    let path = cstr(abs);
    if let Ok(path) = &path {
        let _ = unsafe { libc::chown(path.as_ptr(), meta.uid, meta.gid) };
    }
    let _ = fs::set_permissions(abs, fs::Permissions::from_mode(meta.mode & 0o7777));
    Ok(())
}

fn cstr(path: &Path) -> io::Result<std::ffi::CString> {
    std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

fn check(rc: libc::c_int) -> io::Result<()> {
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn remove_path(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
