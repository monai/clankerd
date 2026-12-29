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
            internal_local_guestd: path("CLANKERD_INTERNAL_LOCAL_GUESTD"),
            cache_dir: path("CLANKERD_CACHE_DIR"),
            internal_vmspawn: path("CLANKERD_INTERNAL_VMSPAWN"),
            internal_guest_management_environment_source: path(
                "CLANKERD_INTERNAL_GUEST_MANAGEMENT_ENVIRONMENT_SOURCE",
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
            || self.internal_vmspawn.is_some()
            || self.internal_local_guestd.is_some();
        let vmspawn_uses_native_defaults = use_vmspawn && self.internal_local_guestd.is_none();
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
            let internal_vmspawn = self.internal_vmspawn.clone().unwrap_or(layout.vmspawn);
            let internal_guest_management_environment_source = self
                .internal_guest_management_environment_source
                .clone()
                .unwrap_or(layout.guest_management_environment);
            let mut populator = VmspawnPopulator::new(
                &internal_vmspawn,
                &internal_guest_management_environment_source,
            );
            let vmm = if let Some(guestd) = &self.internal_local_guestd {
                populator = populator.internal_guestd(guestd);
                VmspawnVmm::internal_guestd(internal_vmspawn, guestd)
            } else {
                VmspawnVmm::new(
                    internal_vmspawn,
                    internal_guest_management_environment_source,
                )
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
