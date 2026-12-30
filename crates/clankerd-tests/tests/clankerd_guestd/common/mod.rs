//! Harness: the real clankerd-guestd binary, driven only through its
//! varlink interface over a unix socket (standing in for vsock). Nothing is faked.
#![allow(dead_code)]

use std::fs;
use std::io::{BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use clankerd_proto::rootdisk::{METHOD_UNPACK_TAR, UnpackTar};
use clankerd_proto::varlink::{self, Call, Reply};
use serde::Serialize;

pub mod tarbuild;

pub struct Guestd {
    child: Child,
    socket: PathBuf,
    _dir: tempfile::TempDir,
}

impl Drop for Guestd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Guestd {
    /// Starts guestd in `--populate` mode; `boot_dir` holds mke2fs.
    pub fn spawn(boot_dir: &Path) -> Self {
        Self::spawn_with_options(boot_dir, false)
    }

    pub fn spawn_lenient(boot_dir: &Path) -> Self {
        Self::spawn_with_options(boot_dir, true)
    }

    fn spawn_with_options(boot_dir: &Path, lenient: bool) -> Self {
        let dir = tempfile::Builder::new().prefix("gd").tempdir().unwrap();
        let socket = dir.path().join("g.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let fd = listener.as_raw_fd();
        let mut cmd = Command::new(test_support::prebuilt_binary("clankerd-guestd"));
        cmd.args(["--populate", "--guest-management-environment-root"])
            .arg(boot_dir)
            .env("LISTEN_FDS", "1")
            .stdin(Stdio::null());
        if lenient {
            cmd.arg("--lenient-ownership");
        }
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
        let child = cmd.spawn().unwrap();
        Guestd {
            child,
            socket,
            _dir: dir,
        }
    }

    /// Plain call: one request, one reply.
    pub fn call<P: Serialize>(&self, method: &str, params: &P) -> Reply {
        self.call_with_stream(method, params, &mut std::io::empty())
    }

    pub fn is_running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    pub fn connect(&self) -> UnixStream {
        let conn = UnixStream::connect(&self.socket).unwrap();
        conn.set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        conn
    }

    pub fn send(&self, method: &str) {
        let mut conn = UnixStream::connect(&self.socket).unwrap();
        varlink::write(
            &mut conn,
            &Call {
                method: method.into(),
                parameters: serde_json::json!({}),
                more: false,
                upgrade: false,
            },
        )
        .unwrap();
    }

    /// Stream-in call: the request, then `stream` until EOF, then half-close.
    pub fn call_with_stream<P: Serialize>(
        &self,
        method: &str,
        params: &P,
        stream: &mut dyn std::io::Read,
    ) -> Reply {
        let mut conn = UnixStream::connect(&self.socket).unwrap();
        varlink::write(
            &mut conn,
            &Call {
                method: method.into(),
                parameters: serde_json::to_value(params).unwrap(),
                more: false,
                upgrade: false,
            },
        )
        .unwrap();
        if method == clankerd_proto::rootdisk::METHOD_POPULATE_DISK {
            let _ = clankerd_proto::rootdisk::write_tar_stream(stream, &mut conn);
        } else {
            let _ = std::io::copy(stream, &mut conn);
            let _ = conn.flush();
            let _ = conn.shutdown(std::net::Shutdown::Write);
        }
        varlink::read::<Reply, _>(&mut BufReader::new(conn))
            .unwrap()
            .expect("guestd closed without replying")
    }
}

/// Guest management environment fixture using the selected native test formatter.
pub fn boot_dir_with_mke2fs() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("boot").tempdir().unwrap();
    let mke2fs = match std::env::var_os("CLANKERD_INTERNAL_TEST_TOOLS") {
        Some(d) => PathBuf::from(d).join("mke2fs"),
        None => ["/usr/sbin/mke2fs", "/sbin/mke2fs", "/usr/bin/mke2fs"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
            .expect("mke2fs (e2fsprogs) must be installed to run these tests"),
    };
    std::fs::create_dir_all(dir.path().join("sbin")).unwrap();
    std::os::unix::fs::symlink(mke2fs, dir.path().join("sbin/mke2fs")).unwrap();
    dir
}

/// Unpacks `tar` into a fresh directory through guestd and returns the directory.
pub fn unpack(tar: &[u8]) -> (tempfile::TempDir, clankerd_proto::varlink::Reply) {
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

pub fn unpack_ok(tar: &[u8]) -> tempfile::TempDir {
    let (dir, reply) = unpack(tar);
    assert_eq!(reply.error, None, "{:?}", reply.parameters);
    dir
}

pub fn lstat(root: &Path, rel: &str) -> fs::Metadata {
    fs::symlink_metadata(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

pub fn xattr_get(path: &Path, name: &str) -> Option<Vec<u8>> {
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

pub fn tool(name: &str) -> String {
    std::env::var_os("CLANKERD_INTERNAL_TEST_TOOLS")
        .map(|dir| PathBuf::from(dir).join(name).to_string_lossy().into_owned())
        .into_iter()
        .chain(
            ["/usr/sbin", "/sbin", "/usr/bin"]
                .into_iter()
                .map(|dir| format!("{dir}/{name}")),
        )
        .find(|path| Path::new(path).exists())
        .unwrap_or_else(|| panic!("{name} (e2fsprogs) must be installed to run these tests"))
}

pub fn debugfs(image: &Path, request: &str) -> String {
    let out = Command::new(tool("debugfs"))
        .args(["-R", request])
        .arg(image)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn e2fsck_clean(image: &Path) {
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
