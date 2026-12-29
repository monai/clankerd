#[cfg(not(clankerd_stable))]
fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    libclankerd::run_internal_fake_guest(&args)
}

#[cfg(clankerd_stable)]
fn main() {}
