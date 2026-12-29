use crate::EngineOptions;
#[cfg(not(clankerd_stable))]
use libclankerd::InternalFakePopulator;
use libclankerd::network::NetworkAttachmentManager;
#[cfg(not(clankerd_stable))]
use libclankerd::vmm::InternalFakeVmm;
use libclankerd::vmm::{InternalLocalProcessVmm, VmspawnVmm};
use libclankerd::{EngineConfig, InternalLocalGuestdPopulator, VmspawnPopulator};
use std::{path::PathBuf, sync::Arc};

impl EngineOptions {
    /// Default engine options honouring the same `CLANKERD_*` environment
    /// variables the CLI reads through clap. Used by non-CLI callers such
    /// as the typed bridge, which take no command-line arguments.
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
        #[cfg(not(clankerd_stable))]
        let internal_fake =
            std::env::var_os("CLANKERD_INTERNAL_FAKE_HYPERVISOR").is_some_and(|v| v == "1");
        #[cfg(clankerd_stable)]
        let internal_fake = false;
        let internal_local =
            std::env::var_os("CLANKERD_INTERNAL_VMSPAWN_LOCAL").is_some_and(|v| v == "1");
        let use_vmspawn = self.internal_local_guestd.is_none()
            && (cfg!(target_os = "macos") || self.internal_vmspawn.is_some());
        let vmspawn_uses_native_defaults = use_vmspawn && !internal_local;
        cfg.cache_dir = if let Some(cache) = &self.cache_dir {
            Some(cache.clone())
        } else if wants_cache
            || vmspawn_uses_native_defaults
            || internal_fake
            || (self.common.state_dir.is_some() && self.runtime_dir.is_none())
        {
            cfg.cache_dir
                .or_else(|| Some(EngineConfig::default_cache_dir()))
        } else {
            None
        };
        if internal_fake {
            #[cfg(not(clankerd_stable))]
            configure_internal_fake(&mut cfg, self.internal_vmspawn.as_ref());
        } else if let Some(guestd) = &self.internal_local_guestd {
            cfg.vmm = Arc::new(InternalLocalProcessVmm::new(guestd));
            if let Some(root) = &self.internal_guest_management_environment_source {
                cfg.populator = Some(Arc::new(InternalLocalGuestdPopulator::new(guestd, root)));
            }
        } else if use_vmspawn {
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
            let mut vmm = VmspawnVmm::new(
                internal_vmspawn,
                internal_guest_management_environment_source,
            );
            if internal_local {
                vmm = vmm.internal_local();
                populator = populator.internal_local();
            }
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

#[cfg(not(clankerd_stable))]
fn configure_internal_fake(cfg: &mut EngineConfig, internal_vmspawn: Option<&PathBuf>) {
    let layout = crate::locate_layout(
        &std::fs::canonicalize(std::env::current_exe().expect("current executable path"))
            .expect("resolve current executable through symlinks"),
    );
    let fake_vmspawn = internal_vmspawn.cloned().unwrap_or(layout.fake_vmspawn);
    cfg.vmm = Arc::new(InternalFakeVmm::new(fake_vmspawn));
    cfg.populator = Some(Arc::new(InternalFakePopulator::new()));
}
