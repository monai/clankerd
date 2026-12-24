//! Guest boot: guestd remains in the guest management environment.
//! The OCI disk and its configured mounts are prepared under /workload;
//! workload_environment owns the separate namespace and child-only root switch.

use std::ffi::{CString, OsStr};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use clankerd_proto::guest::{Clock, Workload};
use clankerd_proto::spawn::ROOT_DEVICE;

use crate::poll::poll_until;

/// Marker file image authors test for (like Docker's `/.dockerenv`).
pub const MARKER: &str = ".clankerdenv";
const DEVICE_WAIT: Duration = Duration::from_secs(10);

/// Initializes management services and the independent workload namespace.
pub fn init(workload: &Workload) -> Result<(), String> {
    mount_pseudo_filesystems().map_err(|e| format!("management mounts: {e}"))?;
    mount("", "/", "", libc::MS_REC | libc::MS_PRIVATE, "").map_err(|e| e.to_string())?;
    wait_for_device(Path::new(ROOT_DEVICE), "root disk").map_err(|e| e.to_string())?;
    let root = Path::new("/workload");
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    mount(ROOT_DEVICE, root, "ext4", libc::MS_NOATIME, "").map_err(|e| e.to_string())?;
    let mounts = crate::volume::prepare_all(
        Path::new("/"),
        root,
        Path::new("/run/clankerd-volumes"),
        &workload.mounts,
    )?;
    crate::workload_environment::prepare_runtime()
        .map_err(|e| format!("workload runtime mount: {e}"))?;
    fs::create_dir_all("/run/clankerd-resolver/etc").map_err(|e| e.to_string())?;
    let resolver = Path::new("/etc/resolv.conf");
    if fs::symlink_metadata(resolver).is_ok() {
        fs::remove_file(resolver).map_err(|e| e.to_string())?;
    }
    std::os::unix::fs::symlink("/run/clankerd-resolver/etc/resolv.conf", resolver)
        .map_err(|e| e.to_string())?;
    match delegate_controllers(Path::new("/sys/fs/cgroup")) {
        Ok(enabled) if enabled.is_empty() => {
            eprintln!("clankerd-guestd: no cgroup v2 controllers available to delegate")
        }
        Ok(_) => {}
        Err(e) => eprintln!("clankerd-guestd: delegating cgroup controllers: {e}"),
    }
    // The hostname belongs to the machine, not to its network: set it
    // whether or not `network` is present (a machine without a network
    // still gets one).
    set_hostname(&workload.hostname);
    crate::network::prepare();
    if let Some(net) = &workload.network
        && let Err(e) = crate::network::setup(net)
    {
        return Err(format!("network setup failed: {e}"));
    }
    if let Some(clock) = &workload.clock
        && let Err(e) = set_clock(clock)
    {
        eprintln!("clankerd-guestd: setting the clock: {e}");
    }
    write_marker(root).map_err(|e| format!("writing /{MARKER}: {e}"))?;
    crate::volume::install_all(root, mounts)?;
    fs::create_dir_all("/run/clankerd-resolver").map_err(|e| e.to_string())?;
    if !Path::new("/run/clankerd-resolver/etc/resolv.conf").exists() {
        fs::write("/run/clankerd-resolver/etc/resolv.conf", "").map_err(|e| e.to_string())?;
    }
    crate::workload_environment::start()?;
    crate::power::start_reaper();
    Ok(())
}

/// Sets the guest hostname. A failure is reported, not fatal, as before:
/// the workload runs under the kernel's default name rather than not at all.
/// An empty name (no host supplied one) leaves the hostname untouched.
fn set_hostname(name: &str) {
    if name.is_empty() {
        return;
    }
    let Ok(hostname) = CString::new(name) else {
        eprintln!("clankerd-guestd: setting hostname: name contains a NUL byte");
        return;
    };
    if unsafe { libc::sethostname(hostname.as_ptr(), name.len()) } < 0 {
        eprintln!(
            "clankerd-guestd: setting hostname: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Writes the `/.clankerdenv` marker under `root`.
pub fn write_marker(root: &Path) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join(MARKER))?;
    Ok(())
}

/// Enables every available cgroup v2 controller for children of the cgroup at
/// `root` (writes `+name` entries to `cgroup.subtree_control`), so that
/// workloads such as dockerd can manage their own limits. Returns the
/// controllers enabled.
pub fn delegate_controllers(root: &Path) -> io::Result<Vec<String>> {
    let available = fs::read_to_string(root.join("cgroup.controllers"))?;
    let mut enabled = Vec::new();
    for name in available.split_whitespace() {
        let write = fs::write(root.join("cgroup.subtree_control"), format!("+{name}"));
        match write {
            Ok(()) => enabled.push(name.to_owned()),
            Err(e) => eprintln!("clankerd-guestd: cannot enable cgroup controller {name}: {e}"),
        }
    }
    Ok(enabled)
}

/// Sets the wall clock to the host's time.
pub fn set_clock(clock: &Clock) -> io::Result<()> {
    let ts = libc::timespec {
        tv_sec: clock.secs as _,
        tv_nsec: clock.nanos as _,
    };
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &ts) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn mount(
    src: impl AsRef<OsStr>,
    target: impl AsRef<OsStr>,
    fstype: &str,
    flags: libc::c_ulong,
    data: &str,
) -> io::Result<()> {
    let (src, target) = (src.as_ref(), target.as_ref());
    let (src_c, target_c, fstype_c, data_c) = (
        CString::new(src.as_bytes())?,
        CString::new(target.as_bytes())?,
        CString::new(fstype)?,
        CString::new(data)?,
    );
    let rc = unsafe {
        libc::mount(
            src_c.as_ptr(),
            target_c.as_ptr(),
            fstype_c.as_ptr(),
            flags,
            data_c.as_ptr().cast(),
        )
    };
    if rc < 0 {
        let e = io::Error::last_os_error();
        let kernel = kernel_log_tail()
            .map(|log| format!("\nkernel log:\n{log}"))
            .unwrap_or_default();
        return Err(io::Error::new(
            e.kind(),
            format!(
                "mount {fstype} {} on {}: {e}{kernel}",
                src.to_string_lossy(),
                target.to_string_lossy()
            ),
        ));
    }
    Ok(())
}

fn kernel_log_tail() -> Option<String> {
    let mut buffer = vec![0u8; 64 * 1024];
    let count = unsafe { libc::klogctl(3, buffer.as_mut_ptr().cast(), buffer.len() as i32) };
    if count <= 0 {
        return None;
    }
    let text = String::from_utf8_lossy(&buffer[..count as usize]);
    let lines: Vec<_> = text.lines().collect();
    Some(lines[lines.len().saturating_sub(16)..].join("\n"))
}

/// virtio-blk devices appear a moment after boot; `/dev` may also still need
/// mounting if libkrun's init has not.
/// Waits for a block device node to appear, mounting devtmpfs on /dev if the
/// kernel has not by the time half the wait is gone. `what` names the disk in
/// the error.
pub fn wait_for_device(device: &Path, what: &str) -> io::Result<()> {
    let half = Instant::now() + DEVICE_WAIT / 2;
    let mut tried_devtmpfs = false;
    let found = poll_until(DEVICE_WAIT, Duration::from_millis(50), || {
        if !tried_devtmpfs && !device.exists() && Instant::now() >= half {
            tried_devtmpfs = true;
            let _ = mount("devtmpfs", "/dev", "devtmpfs", 0, "mode=0755");
        }
        device.exists()
    });
    if found {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "{} did not appear (is the {what} attached?)",
                device.display()
            ),
        ))
    }
}

/// Mounts what a Linux userspace expects, over the image's (usually empty)
/// mount point directories.
fn mount_pseudo_filesystems() -> io::Result<()> {
    let nodev = libc::MS_NOSUID | libc::MS_NODEV;
    let table: [(&str, &str, &str, libc::c_ulong, &str); 8] = [
        ("tmpfs", "/run", "tmpfs", nodev, "mode=0755"),
        ("tmpfs", "/tmp", "tmpfs", nodev, "mode=1777"),
        ("proc", "/proc", "proc", nodev | libc::MS_NOEXEC, ""),
        ("sysfs", "/sys", "sysfs", nodev | libc::MS_NOEXEC, ""),
        ("devtmpfs", "/dev", "devtmpfs", libc::MS_NOSUID, "mode=0755"),
        (
            "devpts",
            "/dev/pts",
            "devpts",
            libc::MS_NOSUID | libc::MS_NOEXEC,
            "mode=0620,ptmxmode=0666",
        ),
        ("tmpfs", "/dev/shm", "tmpfs", nodev, "mode=1777"),
        (
            "cgroup2",
            "/sys/fs/cgroup",
            "cgroup2",
            nodev | libc::MS_NOEXEC,
            "",
        ),
    ];
    for (src, target, fstype, flags, data) in table {
        fs::create_dir_all(target)?;
        let inherited = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        if pseudo_mount_present(&inherited, target, fstype)? {
            eprintln!("clankerd-guestd: reusing inherited {fstype} mount at {target}");
        } else {
            mount(src, target, fstype, flags, data).map_err(|error| {
                io::Error::new(error.kind(), format!("{error}\nmountinfo:\n{inherited}"))
            })?;
        }
    }
    for (link, dest) in [
        ("/dev/ptmx", "pts/ptmx"),
        ("/dev/fd", "/proc/self/fd"),
        ("/dev/stdin", "/proc/self/fd/0"),
        ("/dev/stdout", "/proc/self/fd/1"),
        ("/dev/stderr", "/proc/self/fd/2"),
    ] {
        let _ = fs::remove_file(link);
        std::os::unix::fs::symlink(dest, link)?;
    }
    Ok(())
}

fn pseudo_mount_present(mountinfo: &str, target: &str, expected: &str) -> io::Result<bool> {
    for line in mountinfo.lines().rev() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        if left.split_whitespace().nth(4) != Some(target) {
            continue;
        }
        let actual = right.split_whitespace().next().unwrap_or("");
        if actual != expected {
            return Err(io::Error::other(format!(
                "inherited mount at {target} is {actual}, expected {expected}: {line}"
            )));
        }
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherited_pseudo_mounts_are_reused_only_at_the_expected_type_and_path() {
        let info = "20 1 0:3 / /sys rw,nosuid,nodev,noexec - sysfs sysfs rw\n21 1 0:4 / /dev rw - devtmpfs devtmpfs rw\n22 20 0:5 / /sys/fs/cgroup rw - cgroup2 cgroup2 rw\n";
        assert!(pseudo_mount_present(info, "/sys", "sysfs").unwrap());
        assert!(pseudo_mount_present(info, "/dev", "devtmpfs").unwrap());
        assert!(pseudo_mount_present(info, "/sys/fs/cgroup", "cgroup2").unwrap());
        assert!(!pseudo_mount_present(info, "/proc", "proc").unwrap());
        assert!(pseudo_mount_present(info, "/sys", "tmpfs").is_err());
        assert!(!pseudo_mount_present(info, "/sys/fs", "sysfs").unwrap());
    }

    #[test]
    fn every_available_controller_is_enabled_for_children() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("cgroup.controllers"),
            "cpuset cpu io memory pids\n",
        )
        .unwrap();
        fs::write(dir.path().join("cgroup.subtree_control"), "").unwrap();
        let enabled = delegate_controllers(dir.path()).unwrap();
        assert_eq!(enabled, ["cpuset", "cpu", "io", "memory", "pids"]);
        assert_eq!(
            fs::read_to_string(dir.path().join("cgroup.subtree_control")).unwrap(),
            "+pids"
        );
    }

    #[test]
    fn a_cgroup_root_without_controllers_enables_nothing() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("cgroup.controllers"), "\n").unwrap();
        assert!(delegate_controllers(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn a_missing_cgroup_root_is_an_error_not_a_panic() {
        assert!(delegate_controllers(Path::new("/nonexistent/cgroup")).is_err());
    }

    #[test]
    fn existing_regular_markers_are_truncated() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(MARKER), b"old contents").unwrap();
        write_marker(dir.path()).unwrap();
        assert!(fs::read(dir.path().join(MARKER)).unwrap().is_empty());
    }

    #[test]
    fn marker_symlinks_are_rejected_without_touching_the_target() {
        for existing in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("sentinel");
            if existing {
                fs::write(&target, b"keep").unwrap();
            }
            std::os::unix::fs::symlink(&target, dir.path().join(MARKER)).unwrap();
            assert!(write_marker(dir.path()).is_err());
            assert_eq!(fs::read_link(dir.path().join(MARKER)).unwrap(), target);
            if existing {
                assert_eq!(fs::read(&target).unwrap(), b"keep");
            } else {
                assert!(!target.exists());
            }
        }
    }

    #[test]
    fn the_marker_is_an_empty_file_at_the_root() {
        let dir = tempfile::tempdir().unwrap();
        write_marker(dir.path()).unwrap();
        let meta = fs::metadata(dir.path().join(".clankerdenv")).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.len(), 0);
    }
}
