use std::fs::File;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum CommandOutcome {
    Exited(ExitStatus),
    TimedOut(ExitStatus),
}

pub fn run_bounded(
    command: &mut Command,
    evidence_prefix: &Path,
    timeout: Duration,
) -> io::Result<CommandOutcome> {
    command.stdout(Stdio::from(File::create(
        evidence_prefix.with_extension("stdout"),
    )?));
    command.stderr(Stdio::from(File::create(
        evidence_prefix.with_extension("stderr"),
    )?));
    command.process_group(0);
    let mut child = command.spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(CommandOutcome::Exited(status)),
            Ok(None) => {}
            Err(error) => {
                unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
                let _ = child.wait();
                return Err(error);
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let group = -(child.id() as i32);
    unsafe { libc::kill(group, libc::SIGTERM) };
    thread::sleep(Duration::from_millis(100));
    unsafe { libc::kill(group, libc::SIGKILL) };
    Ok(CommandOutcome::TimedOut(child.wait()?))
}
