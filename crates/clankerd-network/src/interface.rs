//! Own the native interface, its callbacks, and the socket that wakes packet I/O.
use clankerd_network_ipc::{NetworkAttachmentMode, Subnet};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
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
        callback_context: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, c_int),
        timed_out: *mut c_int,
    ) -> *mut c_void;
    fn clankerd_vmnet_stop(
        handle: *mut c_void,
        callback_context: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, c_int),
    ) -> c_int;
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

pub enum CreateError {
    /// macOS may still hold the interface; `late` runs when it is gone.
    TimedOut,
    Failed(String),
    /// The caller must stop the interface.
    Unusable(Interface, String),
}
pub enum StopOutcome {
    Stopped,
    TimedOut,
}

struct LateCompletion(Box<dyn FnOnce(bool) + Send>);
impl LateCompletion {
    fn into_context(late: impl FnOnce(bool) + Send + 'static) -> *mut c_void {
        Box::into_raw(Box::new(Self(Box::new(late)))).cast()
    }
    unsafe fn from_context(context: *mut c_void) -> Self {
        *unsafe { Box::from_raw(context.cast()) }
    }
}
unsafe extern "C" fn late_completion(context: *mut c_void, success: c_int) {
    (unsafe { LateCompletion::from_context(context) }.0)(success != 0);
}

pub struct Interface {
    handle: *mut c_void,
    wake: Arc<UnixDatagram>,
    notifications: UnixDatagram,
}
unsafe impl Send for Interface {}
impl Interface {
    /// Create one machine's interface for a network whose subnets the
    /// daemon has resolved.
    pub fn create(
        interface_id: &str,
        mode: NetworkAttachmentMode,
        bridge_interface: Option<&str>,
        ipv4: Option<Subnet>,
        ipv6: Option<Subnet>,
        late: impl FnOnce(bool) + Send + 'static,
    ) -> Result<Self, CreateError> {
        let range = ipv4.map(ipv4_range);
        let (start, end, mask) = (
            range.as_ref().map(|r| r.0),
            range.as_ref().map(|r| r.1),
            range.as_ref().map(|r| r.2),
        );
        let (notifications, wake) =
            UnixDatagram::pair().map_err(|e| CreateError::Failed(e.to_string()))?;
        notifications
            .set_nonblocking(true)
            .map_err(|e| CreateError::Failed(e.to_string()))?;
        wake.set_nonblocking(true)
            .map_err(|e| CreateError::Failed(e.to_string()))?;
        let wake = Arc::new(wake);
        let strings = [
            Some(interface_id),
            start.map(|a| a.to_string()).as_deref(),
            end.map(|a| a.to_string()).as_deref(),
            mask.map(|a| a.to_string()).as_deref(),
            ipv6.map(|subnet| subnet.address.to_string()).as_deref(),
            bridge_interface,
        ]
        .map(|s| s.map(CString::new).transpose())
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| CreateError::Failed(e.to_string()))?;
        let p: Vec<_> = strings
            .iter()
            .map(|s| s.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()))
            .collect();
        let mut prefix = std::ptr::null_mut();
        let mut timed_out: c_int = 0;
        let context = LateCompletion::into_context(late);
        let handle = unsafe {
            let operation = match mode {
                NetworkAttachmentMode::Shared => CLANKERD_VMNET_SHARED_MODE,
                NetworkAttachmentMode::HostOnly => CLANKERD_VMNET_HOST_MODE,
                NetworkAttachmentMode::Bridged => CLANKERD_VMNET_BRIDGED_MODE,
            };
            clankerd_vmnet_create(
                p[0],
                operation,
                p[1],
                p[2],
                p[3],
                p[4],
                p[5],
                &mut prefix,
                context,
                late_completion,
                &mut timed_out,
            )
        };
        if timed_out != 0 {
            return Err(CreateError::TimedOut);
        }
        drop(unsafe { LateCompletion::from_context(context) });
        if handle.is_null() {
            return Err(CreateError::Failed(
                "vmnet interface creation failed".into(),
            ));
        }
        let interface = Self {
            handle,
            wake,
            notifications,
        };
        let actual = if prefix.is_null() {
            None
        } else {
            let parsed = unsafe { CStr::from_ptr(prefix) }
                .to_str()
                .map_err(|e| e.to_string())
                .and_then(|value| value.parse::<Ipv6Addr>().map_err(|e| e.to_string()));
            unsafe { libc::free(prefix.cast()) };
            match parsed {
                Ok(value) => Some(value),
                Err(error) => return Err(CreateError::Unusable(interface, error)),
            }
        };
        if let Err(error) = crate::subnets::check_reported_ipv6(ipv6, actual) {
            return Err(CreateError::Unusable(interface, error));
        }
        if unsafe { clankerd_vmnet_watch(interface.handle, interface.wake.as_raw_fd()) } != 0 {
            return Err(CreateError::Unusable(
                interface,
                "cannot subscribe to vmnet packet events".into(),
            ));
        }
        Ok(interface)
    }
    pub fn wake(&self) -> Arc<UnixDatagram> {
        self.wake.clone()
    }
    /// Stop the interface on the calling background thread. On timeout the
    /// helper keeps running, and `late` runs when macOS finishes removing it.
    pub fn stop(self, late: impl FnOnce(bool) + Send + 'static) -> Result<StopOutcome, String> {
        let context = LateCompletion::into_context(late);
        let result = unsafe { clankerd_vmnet_stop(self.handle, context, late_completion) };
        if result == 1 {
            return Ok(StopOutcome::TimedOut);
        }
        drop(unsafe { LateCompletion::from_context(context) });
        match result {
            0 => Ok(StopOutcome::Stopped),
            _ => Err("failed".into()),
        }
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

fn ipv4_range(subnet: Subnet) -> (Ipv4Addr, Ipv4Addr, Ipv4Addr) {
    let IpAddr::V4(address) = subnet.address else {
        unreachable!("validate checked the IPv4 subnet");
    };
    let mask = u32::MAX << (32 - subnet.prefix_len);
    let base = u32::from(address);
    (
        Ipv4Addr::from(base + 1),
        Ipv4Addr::from(base | (!mask - 1)),
        Ipv4Addr::from(mask),
    )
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
