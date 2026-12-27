use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut output_dir = PathBuf::from("crates/clankerd-ffi/src");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--output-dir" => {
                output_dir = PathBuf::from(args.next().ok_or("--output-dir requires a value")?);
            }
            other => return Err(format!("unexpected argument: {other}").into()),
        }
    }
    let source = clankerd_ffi_gen::generate()?;
    fs::create_dir_all(&output_dir)?;
    fs::write(output_dir.join("lib.rs"), source)?;
    Ok(())
}
