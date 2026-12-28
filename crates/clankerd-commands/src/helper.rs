//! `vmctl helper install|uninstall|status`: the channel's network helper
//! as a root LaunchDaemon. Outside the contract's resources and not
//! exposed by MCP. Install copies the staged plist from the layout when
//! one is published (archive, bundle) and generates it from the channel
//! constants only in the build tree, where no plist is published.

use crate::EngineOptions;
use libclankerd::channel::{
    CLI_PROGRAM, HELPER_LABEL, HELPER_LOG, HELPER_PROGRAM, ROGER_ROGER_BUNDLE_ID,
};
use libclankerd::{Engine, Error, MachineStatus, MachineSummary, NetworkSelection};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HelperStatus {
    pub installed: bool,
    pub running: bool,
    pub installed_version: Option<String>,
    pub version: String,
    pub matches: bool,
}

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

/// A running machine uses networking unless its network is `none`;
/// the fake hypervisor skips attachment but the saved choice still
/// counts, so a running networked machine blocks a helper replacement.
pub fn uses_networking(status: MachineStatus, network: &NetworkSelection) -> bool {
    status == MachineStatus::Running && !matches!(network, NetworkSelection::None)
}

pub fn in_use_names(machines: &[MachineSummary]) -> Vec<String> {
    machines
        .iter()
        .filter(|machine| uses_networking(machine.state.status, &machine.host_config.network))
        .map(|machine| machine.name.clone())
        .collect()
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

fn state_dir_for(options: &EngineOptions) -> Result<PathBuf, Error> {
    match &options.common.state_dir {
        Some(dir) => Ok(dir.clone()),
        None => Ok(libclankerd::EngineConfig::for_user()?.state_dir),
    }
}

pub fn install(options: &EngineOptions) -> Result<(), Error> {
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
    let state_dir = state_dir_for(options)?;
    if state_dir.exists() {
        let engine = Engine::new(options.config(false)?)?;
        let in_use = in_use_names(&engine.list(false)?);
        if !in_use.is_empty() {
            return Err(Error::conflict(format!(
                "network helper is in use by running machine(s): {}; stop them before running `sudo {CLI_PROGRAM} helper install`",
                in_use.join(", ")
            )));
        }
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

pub fn status() -> Result<HelperStatus, Error> {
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
    Ok(HelperStatus {
        installed,
        running,
        matches: installed_version.as_deref() == Some(version.as_str()),
        installed_version,
        version,
    })
}
