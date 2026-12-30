use std::fs;
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut overlay = PathBuf::from("swift/RogerRoger/overlay.toml");
    let mut output_dir = PathBuf::from("swift/RogerRoger/Sources/RogerRoger/Generated");
    let mut hand_written = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} requires a value"));
        match arg.as_str() {
            "--overlay" => overlay = PathBuf::from(value()?),
            "--output-dir" => output_dir = PathBuf::from(value()?),
            "--check-sources" => hand_written = Some(PathBuf::from(value()?)),
            other => return Err(format!("unexpected argument: {other}").into()),
        }
    }
    let contract = clankerd_commands::describe_contract();
    let overlay = fs::read_to_string(&overlay)?;
    let files = clankerd_app_gen::generate(&contract, &overlay)?;
    fs::create_dir_all(&output_dir)?;
    for entry in fs::read_dir(&output_dir)? {
        let entry = entry?;
        if !files
            .iter()
            .any(|(name, _)| entry.file_name() == name.as_str())
        {
            fs::remove_file(entry.path())?;
        }
    }
    for (name, source) in &files {
        fs::write(output_dir.join(name), source)?;
    }
    if let Some(dir) = hand_written {
        let mut sources = Vec::new();
        read_swift(&dir, &mut sources)?;
        sources.sort();
        clankerd_app_gen::check_hand_written(&contract, &overlay, &sources)?;
    }
    Ok(())
}

fn read_swift(
    dir: &Path,
    sources: &mut Vec<(String, String)>,
) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            if !path.ends_with("Generated") {
                read_swift(&path, sources)?;
            }
        } else if path
            .extension()
            .is_some_and(|extension| extension == "swift")
        {
            sources.push((path.display().to_string(), fs::read_to_string(&path)?));
        }
    }
    Ok(())
}
