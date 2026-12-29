//! Polling for things the kernel creates asynchronously.

use std::time::{Duration, Instant};

/// Calls `ready` every `interval` until it returns true or `limit` passed
/// (it is always called at least once). Returns whether it became ready.
pub fn poll_until(limit: Duration, interval: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if ready() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(interval);
    }
}
