use crate::EngineOptions;
use libclankerd::network::NetworkAttachmentManager;
use libclankerd::vmm::VmspawnVmm;
use libclankerd::{EngineConfig, VmspawnPopulator};
use std::{path::PathBuf, sync::Arc};

impl EngineOptions {
    /// Default engine options honouring the same `CLANKERD_*` environment
    /// variables the CLI reads through clap. Used by non-CLI callers such
    /// as `clankerd-ffi`, which take no command-line arguments.
    pub fn from_env() -> Self {
        let path = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self {
            common: crate::CommonEngineOptions {
                state_dir: path("CLANKERD_STATE_DIR"),
                insecure_registries: std::env::var_os("CLANKERD_INSECURE_REGISTRIES")
                    .map(|value| {
                        value
                            .to_string_lossy()
                            .split(',')
                            .filter(|part| !part.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            runtime_dir: path("CLANKERD_RUNTIME_DIR"),
            #[cfg(not(clankerd_stable))]
            internal_hypervisor_guestd: path("CLANKERD_INTERNAL_HYPERVISOR_GUESTD"),
            #[cfg(clankerd_stable)]
            internal_hypervisor_guestd: None,
            cache_dir: path("CLANKERD_CACHE_DIR"),
            internal_hypervisor_vmspawn: path("CLANKERD_INTERNAL_HYPERVISOR_VMSPAWN"),
            internal_hypervisor_guest_management_environment: path(
                "CLANKERD_INTERNAL_HYPERVISOR_GUEST_MANAGEMENT_ENVIRONMENT",
            ),
        }
    }

    pub fn config(&self, wants_cache: bool) -> Result<EngineConfig, libclankerd::Error> {
        let mut cfg = match &self.common.state_dir {
            None => EngineConfig::for_user()?,
            Some(state_dir) => EngineConfig::scoped(state_dir),
        };
        if let Some(runtime) = &self.runtime_dir {
            cfg.runtime_dir = runtime.clone();
        }
        cfg.insecure_registries = self.common.insecure_registries.clone();
        let use_vmspawn = cfg!(target_os = "macos")
            || self.internal_hypervisor_vmspawn.is_some()
            || self.internal_hypervisor_guestd.is_some();
        let vmspawn_uses_native_defaults = use_vmspawn && self.internal_hypervisor_guestd.is_none();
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
        if use_vmspawn {
            let layout = crate::locate_layout(
                &std::fs::canonicalize(std::env::current_exe().expect("current executable path"))
                    .expect("resolve current executable through symlinks"),
            );
            let internal_hypervisor_vmspawn = self
                .internal_hypervisor_vmspawn
                .clone()
                .unwrap_or(layout.vmspawn);
            let internal_hypervisor_guest_management_environment = self
                .internal_hypervisor_guest_management_environment
                .clone()
                .unwrap_or(layout.guest_management_environment);
            let populator = VmspawnPopulator::new(
                &internal_hypervisor_vmspawn,
                &internal_hypervisor_guest_management_environment,
            );
            let vmm = VmspawnVmm::new(
                &internal_hypervisor_vmspawn,
                &internal_hypervisor_guest_management_environment,
            );
            #[cfg(not(clankerd_stable))]
            let (vmm, populator) = match &self.internal_hypervisor_guestd {
                Some(guestd) => (
                    VmspawnVmm::internal_hypervisor_guestd(&internal_hypervisor_vmspawn, guestd),
                    populator.internal_hypervisor_guestd(guestd),
                ),
                None => (vmm, populator),
            };
            cfg.vmm = Arc::new(vmm);
            cfg.populator = Some(Arc::new(populator));
            if vmspawn_uses_native_defaults {
                cfg.network_attachment_manager =
                    Some(Arc::new(NetworkAttachmentManager::default()));
            }
        }
        Ok(cfg)
    }
}
