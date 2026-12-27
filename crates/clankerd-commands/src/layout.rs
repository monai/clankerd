//! Locating sibling programs and data from the running executable.
//!
//! The executable is resolved through symlinks first, then the layout is
//! recognised by the shape of its path: build tree, archive prefix, or
//! app bundle. Explicit options and environment variables still override
//! the paths found here (see `EngineOptions::config`).

use libclankerd::channel::{DIRECTORY_NAME, HELPER_LABEL};
use std::path::{Path, PathBuf};

/// Programs and data found next to a resolved executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub vmspawn: PathBuf,
    pub network_helper: PathBuf,
    pub guest_management_environment: PathBuf,
    /// `None` in the build tree, where no plist is published next to the
    /// executables; the archive and bundle layouts carry one.
    pub helper_plist: Option<PathBuf>,
}

pub fn locate_layout(executable: &Path) -> Layout {
    let dir = executable.parent().expect("executable has a directory");
    if dir.file_name().is_some_and(|name| name == "Helpers")
        && dir
            .parent()
            .is_some_and(|contents| contents.file_name().is_some_and(|name| name == "Contents"))
    {
        let contents = dir.parent().expect("Helpers parent");
        return Layout {
            vmspawn: dir.join("clankerd-vmspawn"),
            network_helper: dir.join("clankerd-network"),
            guest_management_environment: contents.join("Resources/guest-management-environment"),
            helper_plist: Some(contents.join(format!("Resources/launchd/{HELPER_LABEL}.plist"))),
        };
    }
    if dir.file_name().is_some_and(|name| name == "bin")
        && let Some(prefix) = dir.parent()
    {
        return Layout {
            vmspawn: prefix.join(format!("libexec/{DIRECTORY_NAME}/clankerd-vmspawn")),
            network_helper: prefix.join(format!("libexec/{DIRECTORY_NAME}/clankerd-network")),
            guest_management_environment: prefix.join(format!(
                "share/{DIRECTORY_NAME}/guest-management-environment"
            )),
            helper_plist: Some(prefix.join(format!(
                "share/{DIRECTORY_NAME}/launchd/{HELPER_LABEL}.plist"
            ))),
        };
    }
    Layout {
        vmspawn: dir.join("clankerd-vmspawn"),
        network_helper: dir.join("clankerd-network"),
        guest_management_environment: dir.join("../linux-arm64/guest-management-environment"),
        helper_plist: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_layout_finds_siblings_under_channel_directories() {
        let layout = locate_layout(Path::new("/tmp/pfx/bin/vmctl"));
        assert_eq!(
            layout.vmspawn,
            Path::new(&format!(
                "/tmp/pfx/libexec/{DIRECTORY_NAME}/clankerd-vmspawn"
            ))
        );
        assert_eq!(
            layout.network_helper,
            Path::new(&format!(
                "/tmp/pfx/libexec/{DIRECTORY_NAME}/clankerd-network"
            ))
        );
        assert_eq!(
            layout.guest_management_environment,
            Path::new(&format!(
                "/tmp/pfx/share/{DIRECTORY_NAME}/guest-management-environment"
            ))
        );
        assert_eq!(
            layout.helper_plist,
            Some(PathBuf::from(format!(
                "/tmp/pfx/share/{DIRECTORY_NAME}/launchd/{HELPER_LABEL}.plist"
            )))
        );
    }

    #[test]
    fn build_tree_layout_keeps_sibling_vmspawn_and_linux_arm64_guest() {
        let layout = locate_layout(Path::new("/work/build/artifact/darwin-arm64/vmctl"));
        assert_eq!(
            layout.vmspawn,
            Path::new("/work/build/artifact/darwin-arm64/clankerd-vmspawn")
        );
        assert_eq!(
            layout.network_helper,
            Path::new("/work/build/artifact/darwin-arm64/clankerd-network")
        );
        assert_eq!(
            layout.guest_management_environment,
            Path::new(
                "/work/build/artifact/darwin-arm64/../linux-arm64/guest-management-environment"
            )
        );
        assert_eq!(layout.helper_plist, None);
    }

    #[test]
    fn bundle_layout_finds_helpers_and_resources() {
        let layout = locate_layout(Path::new(
            "/Applications/Roger Roger.app/Contents/Helpers/vmctl",
        ));
        assert_eq!(
            layout.vmspawn,
            Path::new("/Applications/Roger Roger.app/Contents/Helpers/clankerd-vmspawn")
        );
        assert_eq!(
            layout.network_helper,
            Path::new("/Applications/Roger Roger.app/Contents/Helpers/clankerd-network")
        );
        assert_eq!(
            layout.guest_management_environment,
            Path::new(
                "/Applications/Roger Roger.app/Contents/Resources/guest-management-environment"
            )
        );
        assert_eq!(
            layout.helper_plist,
            Some(PathBuf::from(format!(
                "/Applications/Roger Roger.app/Contents/Resources/launchd/{HELPER_LABEL}.plist"
            )))
        );
    }
}
