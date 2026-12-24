//! Own the native interface, its callbacks, and the socket that wakes packet I/O.
use clankerd_network_ipc::{NetworkAttachmentMode, Subnet};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::{fd::AsRawFd, unix::net::UnixDatagram},
    sync::Arc,
};

unsafe extern "C" {
    static CLANKERD_VMNET_SHARED_MODE: u64;
    static CLANKERD_VMNET_HOST_MODE: u64;
    static CLANKERD_VMNET_BRIDGED_MODE: u64;
    fn clankerd_vmnet_create(
        identity: *const c_char,
        operation: u64,
        start: *const c_char,
        end: *const c_char,
        mask: *const c_char,
        prefix: *const c_char,
        shared: *const c_char,
        actual_prefix: *mut *mut c_char,
    ) -> *mut c_void;
    fn clankerd_vmnet_stop(handle: *mut c_void);
    fn clankerd_vmnet_watch(handle: *mut c_void, fd: i32) -> i32;
    fn clankerd_vmnet_read(
        handle: *mut c_void,
        buffers: *mut u8,
        stride: usize,
        sizes: *mut usize,
        capacity: i32,
    ) -> i32;
    fn clankerd_vmnet_write(handle: *mut c_void, buffer: *mut u8, size: usize) -> i32;
    fn clankerd_vmnet_list() -> *mut c_char;
}
pub struct Interface {
    handle: *mut c_void,
    wake: Arc<UnixDatagram>,
    notifications: UnixDatagram,
}
unsafe impl Send for Interface {}
impl Drop for Interface {
    fn drop(&mut self) {
        unsafe { clankerd_vmnet_stop(self.handle) };
    }
}
impl Interface {
    /// Create one machine's interface for a network whose subnets the
    /// daemon has resolved. Returns the routable IPv6 subnet in use,
    /// or `None` when the network has no IPv6.
    pub fn create(
        interface_id: &str,
        mode: NetworkAttachmentMode,
        bridge_interface: Option<&str>,
        ipv4: Option<Subnet>,
        ipv6: Option<Subnet>,
    ) -> Result<(Self, Option<Ipv6Addr>), String> {
        let expected = match ipv6 {
            Some(subnet) => match subnet.address {
                IpAddr::V6(address) => Some(address),
                IpAddr::V4(_) => return Err("IPv6 subnet must be an IPv6 address".into()),
            },
            None => None,
        };
        // Derive the macOS range from the resolved IPv4 subnet. An
        // IPv6-only network still needs one here; it stays internal
        // and is only logged.
        let range: Option<(Ipv4Addr, Ipv4Addr, Ipv4Addr)> = match ipv4 {
            Some(subnet) => Some(ipv4_range(subnet)?),
            None if mode != NetworkAttachmentMode::Bridged => {
                eprintln!(
                    "clankerd-network: IPv6-only network uses internal IPv4 range 192.168.105.0/24"
                );
                Some((
                    Ipv4Addr::new(192, 168, 105, 1),
                    Ipv4Addr::new(192, 168, 105, 254),
                    Ipv4Addr::new(255, 255, 255, 0),
                ))
            }
            None => None,
        };
        let (start, end, mask) = (
            range.as_ref().map(|r| r.0),
            range.as_ref().map(|r| r.1),
            range.as_ref().map(|r| r.2),
        );
        let (notifications, wake) = UnixDatagram::pair().map_err(|e| e.to_string())?;
        notifications
            .set_nonblocking(true)
            .map_err(|e| e.to_string())?;
        wake.set_nonblocking(true).map_err(|e| e.to_string())?;
        let wake = Arc::new(wake);
        let strings = [
            Some(interface_id),
            start.map(|a| a.to_string()).as_deref(),
            end.map(|a| a.to_string()).as_deref(),
            mask.map(|a| a.to_string()).as_deref(),
            expected.map(|p| p.to_string()).as_deref(),
            bridge_interface,
        ]
        .map(|s| s.map(CString::new).transpose())
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
        let p: Vec<_> = strings
            .iter()
            .map(|s| s.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()))
            .collect();
        let mut prefix = std::ptr::null_mut();
        let handle = unsafe {
            let operation = match mode {
                NetworkAttachmentMode::Shared => CLANKERD_VMNET_SHARED_MODE,
                NetworkAttachmentMode::HostOnly => CLANKERD_VMNET_HOST_MODE,
                NetworkAttachmentMode::Bridged => CLANKERD_VMNET_BRIDGED_MODE,
            };
            clankerd_vmnet_create(p[0], operation, p[1], p[2], p[3], p[4], p[5], &mut prefix)
        };
        if handle.is_null() {
            return Err("vmnet interface creation failed".into());
        }
        let interface = Self {
            handle,
            wake,
            notifications,
        };
        let actual = if prefix.is_null() {
            None
        } else {
            let value = unsafe { CStr::from_ptr(prefix) }
                .to_str()
                .map_err(|e| e.to_string())
                .and_then(|value| value.parse::<Ipv6Addr>().map_err(|e| e.to_string()));
            unsafe { libc::free(prefix.cast()) };
            Some(value?)
        };
        // A missing reported subnet is accepted: the requested one is
        // taken as granted. A different one means the machine joined
        // another tool's network. On a network without IPv6, any
        // reported subnet is ignored.
        let actual = match (expected, actual) {
            (Some(expected), Some(actual)) if expected != actual => {
                return Err(format!(
                    "vmnet IPv6 prefix mismatch (requested {expected:?}, returned {actual:?})"
                ));
            }
            (Some(expected), None) => {
                eprintln!(
                    "clankerd-network: vmnet did not report IPv6 prefix; using requested {expected:?}"
                );
                Some(expected)
            }
            (Some(_), Some(actual)) => Some(actual),
            _ => None,
        };
        if unsafe { clankerd_vmnet_watch(handle, interface.wake.as_raw_fd()) } != 0 {
            return Err("cannot subscribe to vmnet packet events".into());
        }
        Ok((interface, actual))
    }
    pub fn wake(&self) -> Arc<UnixDatagram> {
        self.wake.clone()
    }
}
impl crate::packets::PacketIo for Interface {
    fn notifications(&self) -> &UnixDatagram {
        &self.notifications
    }
    fn read(&mut self, batch: &mut crate::packets::Batch) -> io::Result<usize> {
        let count = unsafe {
            clankerd_vmnet_read(
                self.handle,
                batch.data.as_mut_ptr(),
                crate::packets::FRAME_SIZE,
                batch.sizes.as_mut_ptr(),
                crate::packets::BATCH_SIZE as i32,
            )
        };
        if count < 0 {
            Err(io::Error::other("vmnet read failed"))
        } else {
            Ok(count as usize)
        }
    }
    fn write(&mut self, frame: &[u8]) -> io::Result<()> {
        match unsafe { clankerd_vmnet_write(self.handle, frame.as_ptr().cast_mut(), frame.len()) } {
            0 => Ok(()),
            1 => Err(io::ErrorKind::WouldBlock.into()),
            _ => Err(io::Error::other("vmnet write failed")),
        }
    }
}

fn ipv4_range(subnet: Subnet) -> Result<(Ipv4Addr, Ipv4Addr, Ipv4Addr), String> {
    let IpAddr::V4(address) = subnet.address else {
        return Err("IPv4 subnet must be an IPv4 address".into());
    };
    if !(8..=30).contains(&subnet.prefix_len) {
        return Err("expected aligned subnet /8 through /30".into());
    }
    let mask = u32::MAX << (32 - subnet.prefix_len);
    let base = u32::from(address);
    if base & !mask != 0 {
        return Err("expected aligned subnet /8 through /30".into());
    }
    Ok((
        Ipv4Addr::from(base + 1),
        Ipv4Addr::from(base | (!mask - 1)),
        Ipv4Addr::from(mask),
    ))
}

pub fn list() -> Result<Vec<String>, String> {
    let pointer = unsafe { clankerd_vmnet_list() };
    if pointer.is_null() {
        return Err("cannot list vmnet interfaces".into());
    }
    let names = unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .lines()
        .map(str::to_owned)
        .collect();
    unsafe { libc::free(pointer.cast()) };
    Ok(names)
}
