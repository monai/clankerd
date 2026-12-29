//! `helper install|uninstall|status`: the channel's network helper as a
//! root LaunchDaemon. Install copies the staged plist from the layout when
//! one is published (archive, bundle) and generates it from the channel
//! constants only in the build tree, where no plist is published.

use crate::results::HelperStatusRecord;
use libclankerd::Error;
use libclankerd::channel::{
    CLI_PROGRAM, HELPER_LABEL, HELPER_LOG, HELPER_PROGRAM, ROGER_ROGER_BUNDLE_ID,
};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn installed_helper_path() -> PathBuf {
    PathBuf::from("/Library/PrivilegedHelperTools").join(HELPER_PROGRAM)
}

pub fn installed_plist_path() -> PathBuf {
    PathBuf::from("/Library/LaunchDaemons").join(format!("{HELPER_LABEL}.plist"))
}

pub fn helper_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{HELPER_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>/Library/PrivilegedHelperTools/{HELPER_PROGRAM}</string>
    </array>
    <key>StandardErrorPath</key>
    <string>/var/log/{HELPER_LOG}</string>
    <key>AssociatedBundleIdentifiers</key>
    <array>
        <string>{ROGER_ROGER_BUNDLE_ID}</string>
    </array>
    <key>MachServices</key>
    <dict>
        <key>{HELPER_LABEL}</key>
        <true/>
    </dict>
</dict>
</plist>
"#
    )
}

/// Second token of a helper `--version` line (`clankerd-network 0.1.0 (dev)`).
pub fn parse_helper_version(output: &str) -> Option<String> {
    let mut tokens = output.split_whitespace();
    tokens.next()?;
    tokens.next().map(str::to_owned)
}

fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

fn require_root(action: &str) -> Result<(), Error> {
    if is_root() {
        return Ok(());
    }
    Err(Error::invalid_parameter(format!(
        "network helper {action} requires root; run `sudo {CLI_PROGRAM} helper {action}`"
    )))
}

fn run(program: &str, args: &[&str]) -> Result<std::process::Output, Error> {
    Command::new(program)
        .args(args)
        .output()
        .map_err(|error| Error::unavailable(format!("{program} {}: {error}", args.join(" "))))
}

fn run_ok(program: &str, args: &[&str]) -> Result<(), Error> {
    let output = run(program, args)?;
    if output.status.success() {
        return Ok(());
    }
    Err(Error::unavailable(format!(
        "{program} {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

fn is_registered() -> bool {
    run(
        "/bin/launchctl",
        &["print", &format!("system/{HELPER_LABEL}")],
    )
    .is_ok_and(|output| output.status.success())
}

/// Boots the channel's helper out, if registered, and waits until
/// launchd has dropped it, so the files can be replaced.
fn bootout() -> Result<(), Error> {
    if !is_registered() {
        return Ok(());
    }
    run_ok(
        "/bin/launchctl",
        &["bootout", &format!("system/{HELPER_LABEL}")],
    )?;
    for _ in 0..15 {
        if !is_registered() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(Error::unavailable(format!(
        "{HELPER_LABEL} is still registered after bootout"
    )))
}

fn set_root_owned(path: &Path, mode: u32) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| Error::invalid_parameter(format!("invalid path {}", path.display())))?;
    if unsafe { libc::chown(c_path.as_ptr(), 0, 0) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

/// Replaces `destination` with `contents` via a sibling `.new` file so
/// a running process keeps the old inode until the rename.
fn install_contents(contents: &[u8], destination: &Path, mode: u32) -> Result<(), Error> {
    let temp = destination.with_extension("new");
    std::fs::write(&temp, contents)?;
    set_root_owned(&temp, mode)?;
    std::fs::rename(&temp, destination)?;
    Ok(())
}

fn install_file(source: &Path, destination: &Path, mode: u32) -> Result<(), Error> {
    install_contents(&std::fs::read(source)?, destination, mode)
}

fn install_text(text: &str, destination: &Path) -> Result<(), Error> {
    install_contents(text.as_bytes(), destination, 0o644)
}

pub fn install() -> Result<(), Error> {
    require_root("install")?;
    let executable = std::fs::canonicalize(std::env::current_exe()?)
        .map_err(|error| Error::unavailable(format!("resolving current executable: {error}")))?;
    let layout = crate::locate_layout(&executable);
    let source = layout.network_helper.clone();
    if !source.is_file() {
        return Err(Error::not_found(format!(
            "network helper not found at {} (looked next to {})",
            source.display(),
            executable.display()
        )));
    }
    bootout()?;
    let helper_dir = installed_helper_path()
        .parent()
        .expect("installed helper has a directory")
        .to_path_buf();
    std::fs::create_dir_all(&helper_dir)?;
    set_root_owned(&helper_dir, 0o755)?;
    install_file(&source, &installed_helper_path(), 0o755)?;
    match &layout.helper_plist {
        Some(staged) => {
            if !staged.is_file() {
                return Err(Error::not_found(format!(
                    "staged helper plist not found at {}",
                    staged.display()
                )));
            }
            install_file(staged, &installed_plist_path(), 0o644)?;
        }
        None => install_text(&helper_plist(), &installed_plist_path())?,
    }
    run_ok(
        "/bin/launchctl",
        &[
            "bootstrap",
            "system",
            &installed_plist_path().to_string_lossy(),
        ],
    )?;
    Ok(())
}

pub fn uninstall() -> Result<(), Error> {
    require_root("uninstall")?;
    bootout()?;
    for path in [installed_plist_path(), installed_helper_path()] {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub fn status() -> Result<HelperStatusRecord, Error> {
    let helper = installed_helper_path();
    let installed = helper.is_file() && installed_plist_path().is_file();
    let running = is_registered();
    let installed_version = if installed {
        let output = run(&helper.to_string_lossy(), &["--version"])?;
        if !output.status.success() {
            return Err(Error::unavailable(format!(
                "{} --version failed: {}",
                helper.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        parse_helper_version(&String::from_utf8_lossy(&output.stdout))
    } else {
        None
    };
    let version = env!("CARGO_PKG_VERSION").to_owned();
    Ok(HelperStatusRecord {
        installed,
        running,
        matches: installed_version.as_deref() == Some(version.as_str()),
        installed_version,
        version,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_helper_version;

    #[test]
    fn parse_helper_version_reads_the_version_token() {
        assert_eq!(
            parse_helper_version("clankerd-network 0.1.0 (dev)\n"),
            Some("0.1.0".to_owned())
        );
        assert_eq!(parse_helper_version(""), None);
        assert_eq!(parse_helper_version("clankerd-network\n"), None);
    }
}
