use crate::EngineOptions;
use libclankerd::network::NetworkAttachmentManager;
use libclankerd::vmm::{LocalProcessVmm, VmspawnVmm};
use libclankerd::{EngineConfig, LocalGuestdPopulator, VmspawnPopulator};
use std::{path::PathBuf, sync::Arc};

impl EngineOptions {
    pub fn config(&self, wants_cache: bool) -> EngineConfig {
        let mut cfg = self
            .common
            .state_dir
            .as_ref()
            .map_or_else(EngineConfig::for_user, EngineConfig::scoped);
        if let Some(runtime) = &self.runtime_dir {
            cfg.runtime_dir = runtime.clone();
        }
        cfg.insecure_registries = self.common.insecure_registries.clone();
        let dev_local = std::env::var_os("CLANKERD_VMSPAWN_DEV_LOCAL").is_some_and(|v| v == "1");
        let use_vmspawn =
            self.dev_guestd.is_none() && (cfg!(target_os = "macos") || self.vmspawn.is_some());
        let vmspawn_uses_native_defaults = use_vmspawn && !dev_local && !self.boot_dir_root;
        cfg.cache_dir = if let Some(cache) = &self.cache_dir {
            Some(cache.clone())
        } else if wants_cache
            || vmspawn_uses_native_defaults
            || (self.common.state_dir.is_some() && self.runtime_dir.is_none())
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
        } else if use_vmspawn {
            let vmspawn = self
                .vmspawn
                .clone()
                .unwrap_or_else(|| artifact_path("clankerd-vmspawn"));
            let guest_management_environment_source = self
                .guest_management_environment_source
                .clone()
                .unwrap_or_else(|| artifact_path("../linux-arm64/guest-management-environment"));
            let mut populator =
                VmspawnPopulator::new(&vmspawn, &guest_management_environment_source);
            let mut vmm = VmspawnVmm::new(vmspawn, guest_management_environment_source);
            if dev_local {
                vmm = vmm.dev_local();
                populator = populator.dev_local();
            }
            cfg.vmm = Arc::new(vmm);
            cfg.populator = Some(Arc::new(populator));
            if vmspawn_uses_native_defaults {
                cfg.network_attachment_manager =
                    Some(Arc::new(NetworkAttachmentManager::default()));
            }
        }
        cfg
    }
}

fn artifact_path(relative: &str) -> PathBuf {
    std::env::current_exe()
        .expect("current executable path")
        .parent()
        .expect("executable directory")
        .join(relative)
}
