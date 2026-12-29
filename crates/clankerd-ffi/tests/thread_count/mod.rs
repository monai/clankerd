//! Threads in this process.

#[cfg(target_os = "linux")]
pub fn thread_count() -> usize {
    std::fs::read_dir("/proc/self/task").expect("tasks").count()
}

#[cfg(target_os = "macos")]
pub fn thread_count() -> usize {
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: `info` is a plain C struct of exactly `size` bytes.
    unsafe {
        let mut info: libc::proc_taskinfo = std::mem::zeroed();
        let written = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        assert_eq!(written, size, "proc_pidinfo");
        info.pti_threadnum as usize
    }
}
