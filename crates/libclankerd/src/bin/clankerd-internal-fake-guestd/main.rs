#[cfg(not(clankerd_stable))]
mod guestd;
#[cfg(not(clankerd_stable))]
mod populate;

#[cfg(not(clankerd_stable))]
fn main() -> std::io::Result<()> {
    guestd::run()
}

#[cfg(clankerd_stable)]
fn main() {}
