//! Locating sibling programs and data from the running executable.
//!
//! The executable is resolved through symlinks first, then the layout is
//! recognised by the shape of its path: build tree, archive prefix, or
//! app bundle. Explicit options and environment variables still override
//! the paths found here (see `EngineOptions::config`).

use libclankerd::channel::{DIRECTORY_NAME, HELPER_LABEL, HELPER_PROGRAM};
use std::path::{Path, PathBuf};

/// Programs and data found next to a resolved executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub vmspawn: PathBuf,
    /// Internal fake vmspawn shipped only in dev builds.
    pub fake_vmspawn: PathBuf,
    pub network_helper: PathBuf,
    pub guest_management_environment: PathBuf,
    /// `None` in the build tree, where no plist is published next to the
    /// executables; the archive and bundle layouts carry one.
    pub helper_plist: Option<PathBuf>,
}

pub fn locate_layout(executable: &Path) -> Layout {
    let dir = executable.parent().expect("executable has a directory");
    let (vmspawn, fake_vmspawn, network_helper, guest_management_environment, helper_plist) =
        if dir.ends_with("Contents/Helpers") || dir.ends_with("Contents/MacOS") {
            let contents = dir.parent().expect("Contents directory");
            let helpers = contents.join("Helpers");
            (
                helpers.join("clankerd-vmspawn"),
                helpers.join("clankerd-internal-fake-vmspawn"),
                helpers.join(HELPER_PROGRAM),
                contents.join("Resources/guest-management-environment"),
                Some(contents.join(format!("Resources/launchd/{HELPER_LABEL}.plist"))),
            )
        } else if dir.file_name().is_some_and(|name| name == "bin")
            && let Some(prefix) = dir.parent()
        {
            (
                prefix.join(format!("libexec/{DIRECTORY_NAME}/clankerd-vmspawn")),
                prefix.join(format!(
                    "libexec/{DIRECTORY_NAME}/clankerd-internal-fake-vmspawn"
                )),
                prefix.join(format!("libexec/{DIRECTORY_NAME}/{HELPER_PROGRAM}")),
                prefix.join(format!(
                    "share/{DIRECTORY_NAME}/guest-management-environment"
                )),
                Some(prefix.join(format!(
                    "share/{DIRECTORY_NAME}/launchd/{HELPER_LABEL}.plist"
                ))),
            )
        } else {
            (
                dir.join("clankerd-vmspawn"),
                dir.join("clankerd-internal-fake-vmspawn"),
                dir.join(HELPER_PROGRAM),
                dir.join("../linux-arm64/guest-management-environment"),
                None,
            )
        };
    Layout {
        vmspawn,
        fake_vmspawn,
        network_helper,
        guest_management_environment,
        helper_plist,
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
            layout.fake_vmspawn,
            Path::new(&format!(
                "/tmp/pfx/libexec/{DIRECTORY_NAME}/clankerd-internal-fake-vmspawn"
            ))
        );
        assert_eq!(
            layout.network_helper,
            Path::new(&format!(
                "/tmp/pfx/libexec/{DIRECTORY_NAME}/{HELPER_PROGRAM}"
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
            layout.fake_vmspawn,
            Path::new("/work/build/artifact/darwin-arm64/clankerd-internal-fake-vmspawn")
        );
        assert_eq!(
            layout.network_helper,
            Path::new(&format!(
                "/work/build/artifact/darwin-arm64/{HELPER_PROGRAM}"
            ))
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
    fn bundle_app_executable_finds_the_same_paths_as_a_helper() {
        let app = std::env::temp_dir().join("R.app");
        assert_eq!(
            locate_layout(&app.join("Contents/MacOS/R")),
            locate_layout(&app.join("Contents/Helpers/vmctl-dev"))
        );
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
            layout.fake_vmspawn,
            Path::new(
                "/Applications/Roger Roger.app/Contents/Helpers/clankerd-internal-fake-vmspawn"
            )
        );
        assert_eq!(
            layout.network_helper,
            Path::new(&format!(
                "/Applications/Roger Roger.app/Contents/Helpers/{HELPER_PROGRAM}"
            ))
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
