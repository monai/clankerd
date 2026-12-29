#[cfg(not(clankerd_stable))]
fn main() -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let guestd = std::env::current_exe()?
        .parent()
        .ok_or_else(|| std::io::Error::other("current executable has no parent"))?
        .join("clankerd-internal-fake-guestd");
    let mut command = std::process::Command::new(guestd);
    command.args(std::env::args().skip(1));
    Err(command.exec())
}

#[cfg(clankerd_stable)]
fn main() {}
