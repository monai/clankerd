//! Cancelling a stream ends its pending `next()` and releases its
//! threads. Alone in its binary, so no other test moves the count.

#![cfg(not(clankerd_stable))]

mod thread_count;

use clankerd_ffi::*;
use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};
use thread_count::thread_count;

fn poll_once<F: Future>(future: std::pin::Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn cancelled_streams_release_their_threads() {
    let scratch = tempfile::tempdir().expect("scratch dir");
    // SAFETY: single test in this binary.
    unsafe {
        std::env::set_var("CLANKERD_INTERNAL_FAKE_HYPERVISOR", "1");
        std::env::set_var(
            "CLANKERD_INTERNAL_VMSPAWN",
            test_support::built_fake_vmspawn(),
        );
        std::env::set_var("CLANKERD_STATE_DIR", scratch.path().join("state"));
        std::env::set_var("CLANKERD_RUNTIME_DIR", scratch.path().join("runtime"));
        std::env::set_var("CLANKERD_CACHE_DIR", scratch.path().join("cache"));
    }
    let engine = engine_open(ClankerdEngineOptions::default()).expect("engine open");
    engine
        .machine_run(MachineRunArgs {
            detach: true,
            name: Some("m1".to_owned()),
            network: Some("none".to_owned()),
            image: "alpine:3.20".to_owned(),
            cmd: vec!["sleep".to_owned(), "600".to_owned()],
            ..Default::default()
        })
        .expect("detached run");

    let before = thread_count();
    let events = engine.events().expect("events stream");
    let exec = engine
        .machine_exec(MachineExecArgs {
            machine: "m1".to_owned(),
            cmd: vec!["sleep".to_owned(), "300".to_owned()],
            ..Default::default()
        })
        .expect("machine exec");
    let mut next_event = std::pin::pin!(events.next());
    let mut next_chunk = std::pin::pin!(exec.next());
    assert!(poll_once(next_event.as_mut()).is_pending());
    assert!(poll_once(next_chunk.as_mut()).is_pending());
    assert!(thread_count() > before, "the streams run threads");

    let cancelled = Instant::now();
    events.cancel();
    exec.cancel();
    assert_eq!(poll_once(next_event.as_mut()), Poll::Ready(Ok(None)));
    assert_eq!(poll_once(next_chunk.as_mut()), Poll::Ready(Ok(None)));
    while thread_count() != before && cancelled.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let after = thread_count();

    engine
        .machine_rm(MachineRmArgs {
            force: true,
            machines: vec!["m1".to_owned()],
        })
        .expect("machine rm");
    assert_eq!(after, before, "threads 1 s after cancel");
}
