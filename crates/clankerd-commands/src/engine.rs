use crate::EngineOptions;
use libclankerd::network::NetworkAttachmentManager;
use libclankerd::vmm::{LocalProcessVmm, VmspawnVmm};
use libclankerd::{EngineConfig, LocalGuestdPopulator, VmspawnPopulator};
use std::{path::PathBuf, sync::Arc};

impl EngineOptions {
    pub fn config(&self, wants_cache: bool) -> EngineConfig {
        let mut cfg = self
            .state_dir
            .as_ref()
            .map_or_else(EngineConfig::for_user, EngineConfig::scoped);
        if let Some(runtime) = &self.runtime_dir {
            cfg.runtime_dir = runtime.clone();
        }
        cfg.insecure_registries = self.insecure_registries.clone();
        let dev_local = std::env::var_os("CLANKERD_VMSPAWN_DEV_LOCAL").is_some_and(|v| v == "1");
        let libkrun = self.dev_guestd.is_none()
            && (cfg!(target_os = "macos") || self.vmspawn.is_some())
            && !dev_local
            && !self.boot_dir_root;
        cfg.cache_dir = if let Some(cache) = &self.cache_dir {
            Some(cache.clone())
        } else if wants_cache || libkrun || (self.state_dir.is_some() && self.runtime_dir.is_none())
        {
            cfg.cache_dir
                .or_else(|| Some(EngineConfig::default_cache_dir()))
        } else {
            None
        };
        if let Some(guestd) = &self.dev_guestd {
            cfg.vmm = Arc::new(LocalProcessVmm::new(guestd));
            if let Some(root) = &self.guest_management_environment_source {
                cfg.populator = Some(Arc::new(LocalGuestdPopulator::new(guestd, root)));
            }
        } else if cfg!(target_os = "macos") || self.vmspawn.is_some() {
            let vmspawn = self
                .vmspawn
                .clone()
                .unwrap_or_else(|| sibling("clankerd-vmspawn"));
            let guest_management_environment_source = self
                .guest_management_environment_source
                .clone()
                .unwrap_or_else(|| sibling("../linux-arm64/guest-management-environment"));
            let mut populator =
                VmspawnPopulator::new(&vmspawn, &guest_management_environment_source);
            let mut vmm = VmspawnVmm::new(vmspawn, guest_management_environment_source);
            if dev_local {
                vmm = vmm.dev_local();
                populator = populator.dev_local();
            }
            cfg.vmm = Arc::new(vmm);
            cfg.populator = Some(Arc::new(populator));
            if !dev_local && !self.boot_dir_root {
                cfg.network_attachment_manager =
                    Some(Arc::new(NetworkAttachmentManager::default()));
            }
        }
        cfg
    }
}

/// Resolve one artifact-relative executable path; no host or former-layout search.
fn sibling(relative: &str) -> PathBuf {
    std::env::current_exe()
        .expect("current executable path")
        .parent()
        .expect("executable directory")
        .join(relative)
}
