//! `Engine`: the library's entry point.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::config::{HostConfig, MachineConfig, PullPolicy};
use crate::error::{Error, Result};
use crate::events::EventAction;
use crate::events::MachineEvent;
use crate::events::{EventBus, Events};
use crate::image_config::ImageConfig;
use crate::images::{ImageInfo, ImageStore};
use crate::machine::{MachineHandle, MachineSummary};
use crate::network::{NetworkAttachmentManager, NetworkAttachmentSpec};
use crate::rootdisk::{BaseDiskPopulator, clone_file, ensure_base_disk};
use crate::state::MachineState;
use crate::store::{MachineRecord, Store};
use crate::tunnel::{MachineTunnels, validate_socket_bindings};
use crate::vmm::{UnavailableVmm, Vmm};
use crate::volumes::{VolumeInfo, VolumeStore};

/// File name of a machine's root disk inside its state directory.
pub const ROOT_DISK: &str = "root.ext4";

pub struct EngineConfig {
    /// Persistent per-machine config and state.
    pub state_dir: PathBuf,
    /// Short-lived sockets. Kept apart because unix socket paths are length-limited.
    pub runtime_dir: PathBuf,
    pub vmm: Arc<dyn Vmm>,
    /// How long `MachineHandle::start` waits for the guest's ready event.
    pub start_timeout: Duration,
    /// Image cache (blobs, image records, base disks). When `None`, images
    /// are not resolved: machines are created without a pinned digest or root disk.
    pub cache_dir: Option<PathBuf>,
    /// Builds base disks; required to create machines when `cache_dir` is set.
    pub populator: Option<Arc<dyn BaseDiskPopulator>>,
    /// Registries (`host:port`) reached over plain HTTP, like Docker's
    /// `insecure-registries`.
    pub insecure_registries: Vec<String>,
    /// Gives machines a native virtio NIC through the system helper. Without one,
    /// machines boot with no NIC.
    pub network_attachment_manager: Option<Arc<NetworkAttachmentManager>>,
}

impl EngineConfig {
    /// A configuration with no usable VMM; set [`EngineConfig::vmm`].
    pub fn new(state_dir: impl Into<PathBuf>, runtime_dir: impl Into<PathBuf>) -> Self {
        EngineConfig {
            state_dir: state_dir.into(),
            runtime_dir: runtime_dir.into(),
            vmm: Arc::new(UnavailableVmm),
            start_timeout: Duration::from_secs(30),
            cache_dir: None,
            populator: None,
            insecure_registries: Vec::new(),
            network_attachment_manager: None,
        }
    }

    pub fn scoped(state_dir: impl Into<PathBuf>) -> Self {
        let state_dir = state_dir.into();
        let mut config = Self::new(&state_dir, state_dir.join("runtime"));
        config.cache_dir = Some(state_dir.join("cache"));
        config
    }

    /// Per-user default image cache location
    /// (`~/Library/Caches/<channel directory>` on macOS).
    pub fn default_cache_dir() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        if cfg!(target_os = "macos") {
            home.join("Library/Caches")
                .join(crate::channel::DIRECTORY_NAME)
        } else {
            std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".cache"))
                .join(crate::channel::DIRECTORY_NAME)
        }
    }

    /// Per-user default locations, all named after the channel.
    pub fn for_user() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let state = if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
                .join(crate::channel::DIRECTORY_NAME)
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share"))
                .join(crate::channel::DIRECTORY_NAME)
        };
        let runtime = if cfg!(target_os = "macos") {
            // Fixed per channel under the user's own temporary area, not
            // TMPDIR or XDG_RUNTIME_DIR, so every process agrees. A
            // confstr failure is an error, not a $TMPDIR fallback.
            darwin_user_temp_dir()?.join(crate::channel::DIRECTORY_NAME)
        } else {
            std::env::var_os("XDG_RUNTIME_DIR")
                .map(|d| PathBuf::from(d).join(crate::channel::DIRECTORY_NAME))
                .unwrap_or_else(|| {
                    std::env::temp_dir().join(format!(
                        "{}-{}",
                        crate::channel::DIRECTORY_NAME,
                        unsafe { libc::getuid() }
                    ))
                })
        };
        Ok(Self::new(state, runtime))
    }
}

#[cfg(not(target_os = "macos"))]
fn darwin_user_temp_dir() -> Result<PathBuf> {
    Ok(std::env::temp_dir())
}

#[cfg(target_os = "macos")]
fn darwin_user_temp_dir() -> Result<PathBuf> {
    let needed = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, std::ptr::null_mut(), 0) };
    if needed == 0 {
        return Err(Error::unavailable(
            "confstr(_CS_DARWIN_USER_TEMP_DIR) returned no size",
        ));
    }
    let mut buffer = vec![0u8; needed];
    let written = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    if written == 0 || written > needed {
        return Err(Error::unavailable(format!(
            "confstr(_CS_DARWIN_USER_TEMP_DIR) returned {written} bytes for a {needed}-byte buffer"
        )));
    }
    // confstr NUL-terminates when the buffer is large enough.
    while matches!(buffer.last(), Some(0)) {
        buffer.pop();
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&buffer).into_owned()))
}

/// State shared by `Engine` and every `MachineHandle` (and monitor threads).
pub(crate) struct Inner {
    pub store: Store,
    pub runtime_dir: PathBuf,
    pub vmm: Arc<dyn Vmm>,
    pub start_timeout: Duration,
    pub images: Option<ImageStore>,
    pub populator: Option<Arc<dyn BaseDiskPopulator>>,
    pub network_attachment_manager: Option<Arc<NetworkAttachmentManager>>,
    /// Serialises state read-modify-write; holds ids whose start is in flight.
    pub guarded: Mutex<HashSet<String>>,
    /// Signalled on every state change.
    pub changed: Condvar,
    /// Machines whose VMM was killed on purpose (their end is exit code 137, not `dead`).
    pub forced: Mutex<HashSet<String>>,
    /// Machines stopped through the API: their end keeps its exit code
    /// instead of counting as a crash.
    pub stopped: Mutex<HashSet<String>>,
    /// Tunnel resources of running machines, by id.
    pub tunnels: Mutex<HashMap<String, Arc<MachineTunnels>>>,
    pub events: EventBus,
}

impl Inner {
    pub fn lock(&self) -> MutexGuard<'_, HashSet<String>> {
        self.guarded.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Atomically modifies a machine's persisted state and wakes waiters.
    pub fn update_state(&self, id: &str, f: impl FnOnce(&mut MachineState)) -> Result<()> {
        let _g = self.lock();
        let mut state = self.store.load_state(id)?;
        f(&mut state);
        self.store.save_state(id, &state)?;
        self.changed.notify_all();
        Ok(())
    }

    pub fn forced(&self) -> MutexGuard<'_, HashSet<String>> {
        self.forced.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stopped(&self) -> MutexGuard<'_, HashSet<String>> {
        self.stopped.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn tunnels(&self) -> MutexGuard<'_, HashMap<String, Arc<MachineTunnels>>> {
        self.tunnels.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Closes the host side of a machine's tunnels (listeners, host endpoint).
    /// Emits an event for a machine (best effort: a machine already gone is skipped).
    pub fn emit(&self, id: &str, action: EventAction, exit_code: Option<i32>) {
        let name = match self.store.load(id) {
            Ok((record, _)) => record.name,
            Err(_) => return,
        };
        self.emit_named(id, name, action, exit_code);
    }

    pub fn emit_named(&self, id: &str, name: String, action: EventAction, exit_code: Option<i32>) {
        self.events.emit(MachineEvent {
            action,
            machine_id: id.to_owned(),
            machine_name: name,
            time: SystemTime::now(),
            exit_code,
        });
    }

    pub fn drop_tunnels(&self, id: &str) {
        let removed = self.tunnels().remove(id);
        drop(removed);
    }

    pub fn network_attachment_spec(&self, id: &str) -> Result<NetworkAttachmentSpec> {
        let (record, _) = self.store.load(id)?;
        let network = match &record.host_config.network_id {
            Some(network_id) => {
                Some(crate::networks::VirtualNetworkStore::lock(&self.store)?.resolve(network_id)?)
            }
            None => None,
        };
        Ok(NetworkAttachmentSpec {
            machine_id: id.to_owned(),
            network,
            state_dir: self.store.state_dir(),
        })
    }

    /// Where the guest dials the host (stands in for a vsock port).
    pub fn host_socket_path(&self, id: &str) -> PathBuf {
        self.runtime_dir
            .join(format!("{}.host", crate::short_generated_id(id)))
    }

    pub fn socket_path(&self, id: &str) -> PathBuf {
        self.runtime_dir
            .join(format!("{}.sock", crate::short_generated_id(id)))
    }

    /// The cached image for `reference` per `policy`, and its cached base disk.
    pub fn resolve_image(
        &self,
        reference: &str,
        policy: PullPolicy,
    ) -> Result<(ImageInfo, ImageConfig, PathBuf)> {
        let store = self
            .images
            .as_ref()
            .ok_or_else(|| Error::unavailable("no image cache configured"))?;
        let image = match (policy, store.find(reference)?) {
            (PullPolicy::Missing, Some(image)) | (PullPolicy::Never, Some(image)) => image,
            (PullPolicy::Never, None) => {
                return Err(Error::not_found(format!(
                    "no such image: {reference} (pull policy is never)"
                )));
            }
            (PullPolicy::Missing, None) | (PullPolicy::Always, _) => store.pull(reference)?,
        };
        let defaults = ImageConfig::parse(&image.config)?;
        let populator = self
            .populator
            .as_deref()
            .ok_or_else(|| Error::unavailable("no base disk populator configured"))?;
        let (base_disk, _) = ensure_base_disk(store, populator, &image)?;
        Ok((image, defaults, base_disk))
    }

    /// Finds a machine by exact name, exact id or unique id prefix.
    pub fn resolve(&self, key: &str) -> Result<MachineRecord> {
        let _g = self.lock();
        self.resolve_locked(key)
    }

    fn resolve_locked(&self, key: &str) -> Result<MachineRecord> {
        if crate::generated_id::is_full(key) {
            match self.store.load(key) {
                Ok((record, _)) => return Ok(record),
                Err(error) if error.kind() == crate::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let records = self
            .store
            .ids()?
            .into_iter()
            .map(|id| self.store.load(&id).map(|(record, _)| record));
        crate::generated_id::resolve(records, key, "machine", |r| (&r.id, &r.name))
    }
}

#[derive(Clone)]
pub struct Engine {
    pub(crate) inner: Arc<Inner>,
}

impl Engine {
    /// Opens (creating if needed) the state and reattaches to machines left
    /// running by a previous process, recording the exit of those that ended.
    pub fn new(config: EngineConfig) -> Result<Self> {
        fs::create_dir_all(&config.runtime_dir)?;
        let inner = Arc::new(Inner {
            store: Store::open(&config.state_dir)?,
            runtime_dir: config.runtime_dir,
            vmm: config.vmm,
            start_timeout: config.start_timeout,
            images: match &config.cache_dir {
                Some(dir) => Some(ImageStore::open(dir, config.insecure_registries)?),
                None => None,
            },
            populator: config.populator,
            network_attachment_manager: config.network_attachment_manager,
            guarded: Mutex::default(),
            changed: Condvar::new(),
            forced: Mutex::default(),
            stopped: Mutex::default(),
            tunnels: Mutex::default(),
            events: EventBus::default(),
        });
        for id in inner.store.ids()? {
            crate::machine::reattach(&inner, &id);
        }
        crate::clockwatch::spawn(Arc::downgrade(&inner));
        Ok(Engine { inner })
    }

    /// Creates a machine in state `created`.
    pub fn create(
        &self,
        name: Option<&str>,
        config: MachineConfig,
        mut host_config: HostConfig,
    ) -> Result<MachineHandle> {
        if config.image.is_empty() {
            return Err(Error::invalid_parameter("image is required"));
        }
        if self.inner.images.is_none() && config.entrypoint.is_empty() && config.cmd.is_empty() {
            return Err(Error::invalid_parameter("no command specified"));
        }
        validate_stop_signal(&config.stop_signal)?;
        validate_socket_bindings(&host_config.socket_bindings)?;
        crate::mount::validate(&host_config.mounts)?;
        if let Some(name) = name {
            validate_name(name)?;
        }
        let id = crate::generated_id::generate()?;
        let name = name.map_or_else(|| format!("machine-{}", &id[..8]), str::to_owned);

        let requested = config.clone();
        let mut config = config;
        let mut image_config = None;
        let _image_lock = self
            .inner
            .images
            .as_ref()
            .map(ImageStore::lock)
            .transpose()?;
        let base = if self.inner.images.is_some() {
            let (image, defaults, base) = self
                .inner
                .resolve_image(&config.image, host_config.pull_policy)?;
            config = defaults.merge(&config)?;
            validate_stop_signal(&config.stop_signal)?;
            image_config = Some(defaults);
            Some((image.id, base))
        } else {
            None
        };

        let networks = crate::networks::VirtualNetworkStore::lock(&self.inner.store)?;
        let new_volumes;
        {
            let _g = self.inner.lock();
            for existing in self.inner.store.ids()? {
                let (record, _) = self.inner.store.load(&existing)?;
                if record.name == name {
                    return Err(Error::conflict(format!(
                        "machine name \"{name}\" is already in use by {}",
                        crate::short_generated_id(&record.id)
                    )));
                }
            }
            networks.assign(&mut host_config)?;
            let volumes = self.volume_store();
            new_volumes = crate::mount::ensure_volume(&volumes, &host_config.mounts)?;
            let record = MachineRecord {
                id: id.clone(),
                name,
                created: SystemTime::now(),
                config,
                requested,
                host_config: host_config.into(),
                image_id: base.as_ref().map(|(id, _)| id.clone()).unwrap_or_default(),
                image_config,
            };
            if let Err(e) = self.inner.store.create(&record, &MachineState::created()) {
                for v in &new_volumes {
                    let _ = volumes.remove(v);
                }
                return Err(e);
            }
        }
        drop(networks);
        if let Some((_, base)) = base {
            let disk = self.inner.store.machine_dir(&id).join(ROOT_DISK);
            if let Err(e) = clone_file(&base, &disk) {
                let _ = self.inner.store.remove(&id);
                for v in &new_volumes {
                    let _ = self.volume_store().remove(v);
                }
                return Err(e);
            }
        }
        self.inner.emit(&id, EventAction::Created, None);
        Ok(MachineHandle::new(self.inner.clone(), id))
    }

    /// Re-reads the store and reconciles machines whose VMM process died,
    /// as opening the engine does, without starting new threads. Call it
    /// before listing or inspecting so a long-lived engine sees changes
    /// made by other processes.
    pub fn refresh(&self) -> Result<()> {
        for id in self.inner.store.ids()? {
            let state = self.inner.store.load_state(&id)?;
            crate::machine::reconcile_dead(&self.inner, &id, &state);
        }
        Ok(())
    }

    /// Subscribes to machine events: created, started, exited and so on, in
    /// the order they happen. Sees events from this point on.
    pub fn events(&self) -> Events {
        self.inner.events.subscribe()
    }

    /// Pulls `reference` into the image cache (always contacting the registry)
    /// and returns the cached image.
    pub fn pull(&self, reference: &str) -> Result<ImageInfo> {
        let store = self.image_store()?;
        let _lock = store.lock()?;
        store.pull(reference)
    }

    /// Lists cached images, newest pull first.
    pub fn images(&self) -> Result<Vec<ImageInfo>> {
        let store = self.image_store()?;
        let _lock = store.lock()?;
        store.list()
    }

    pub fn remove_image(&self, reference: &str, force: bool) -> Result<String> {
        let store = self.image_store()?;
        let _lock = store.lock()?;
        store.remove(reference, force)
    }

    fn image_store(&self) -> Result<&ImageStore> {
        self.inner
            .images
            .as_ref()
            .ok_or_else(|| Error::unavailable("no image cache configured"))
    }

    fn volume_store(&self) -> VolumeStore {
        VolumeStore::new(self.inner.store.volumes_dir())
    }

    /// Lists named volumes by name.
    pub fn volumes(&self) -> Result<Vec<VolumeInfo>> {
        self.volume_store().list()
    }

    /// Inspects a named volume.
    pub fn volume(&self, name: &str) -> Result<VolumeInfo> {
        self.volume_store().get(name)
    }

    /// Creates a sparse volume (`size` bytes, default 16 GiB). Machines also
    /// create theirs on demand; this is for volumes made ahead of time.
    pub fn create_volume(&self, name: &str, size: Option<u64>) -> Result<VolumeInfo> {
        let _g = self.inner.lock();
        self.volume_store().create(name, size)
    }

    /// Deletes a volume and its data. Refused while a machine mounts it.
    pub fn remove_volume(&self, name: &str) -> Result<()> {
        let _g = self.inner.lock();
        let store = self.volume_store();
        store.get(name)?;
        if let Some(user) = crate::volumes::users_of(&self.inner, name, None)?.first() {
            return Err(Error::conflict(format!(
                "volume \"{name}\" is in use by machine {user}"
            )));
        }
        store.remove(name)
    }

    /// Looks a machine up by name, id or unique id prefix.
    pub fn get(&self, key: &str) -> Result<MachineHandle> {
        let record = self.inner.resolve(key)?;
        Ok(MachineHandle::new(self.inner.clone(), record.id))
    }

    /// Lists machines, newest first; only running ones unless `all`.
    pub fn list(&self, all: bool) -> Result<Vec<MachineSummary>> {
        let mut out = Vec::new();
        for id in self.inner.store.ids()? {
            let summary = MachineHandle::new(self.inner.clone(), id).summary()?;
            if all || summary.state.status == crate::MachineStatus::Running {
                out.push(summary);
            }
        }
        out.sort_by_key(|i| std::cmp::Reverse(i.created));
        Ok(out)
    }
}

/// Empty is allowed (SIGTERM).
fn validate_stop_signal(signal: &str) -> Result<()> {
    if signal.is_empty() {
        return Ok(());
    }
    crate::signal::parse_signal(signal)
        .map(drop)
        .map_err(|e| Error::invalid_parameter(format!("invalid stop signal: {e}")))
}

fn validate_name(name: &str) -> Result<()> {
    let mut chars = name.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if ok {
        Ok(())
    } else {
        Err(Error::invalid_parameter(format!(
            "invalid machine name \"{name}\": must match [a-zA-Z0-9][a-zA-Z0-9_.-]*"
        )))
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;
    use crate::mount::{self, Mount};
    use clankerd_proto::guest::GuestMount;

    #[test]
    fn attachment_plans_follow_saved_identity_across_updates() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(EngineConfig::new(
            dir.path().join("state"),
            dir.path().join("run"),
        ))
        .unwrap();
        let attachment = Mount::volume("data", "/app/data").with_size(1 << 20);
        let machine = engine
            .create(
                None,
                MachineConfig {
                    image: "example".to_owned(),
                    cmd: vec!["true".to_owned()],
                    ..Default::default()
                },
                HostConfig {
                    mounts: vec![attachment.clone(), Mount::bind(dir.path(), "/bind")],
                    ..Default::default()
                },
            )
            .unwrap();
        let store = &engine.inner.store;
        let plan = |has_root: bool| {
            let (record, _) = store.load(machine.id()).unwrap();
            mount::plan(
                &engine.volume_store(),
                &record.host_config.mounts,
                has_root,
                true,
            )
            .unwrap()
            .guest
        };
        let pending = |has_root: bool| match &plan(has_root)[0] {
            GuestMount::Volume { initialize, .. } => *initialize,
            other => panic!("expected a volume plan, got {other:?}"),
        };
        assert!(pending(true));
        assert!(!pending(false));
        assert!(matches!(plan(true)[1], GuestMount::Bind { .. }));
        let info = machine.inspect().unwrap();
        assert_eq!(info.host_config.mounts[0], attachment);
        let (mut record, _) = store.load(machine.id()).unwrap();
        mount::mark_initialized(&mut record.host_config.mounts);
        store.save_record(&record).unwrap();
        assert!(!pending(true));

        let mut host = info.host_config;
        host.cpus = Some(3);
        machine.update(&info.config, host.clone()).unwrap();
        assert!(!pending(true));
        host.mounts[0] = Mount::volume("data", "/app//./data/").with_size(2 << 20);
        machine.update(&info.config, host.clone()).unwrap();
        assert!(
            matches!(plan(true)[0], GuestMount::Volume { initialize: false, size, .. } if size == 2 << 20)
        );

        host.mounts.remove(0);
        machine.update(&info.config, host.clone()).unwrap();
        assert!(matches!(plan(true).as_slice(), [GuestMount::Bind { .. }]));
        host.mounts.insert(0, attachment);
        machine.update(&info.config, host.clone()).unwrap();
        assert!(pending(true));

        let (mut record, _) = store.load(machine.id()).unwrap();
        mount::mark_initialized(&mut record.host_config.mounts);
        store.save_record(&record).unwrap();
        host.mounts
            .push(Mount::volume("extra", "/extra").with_size(1 << 20));
        machine.update(&info.config, host.clone()).unwrap();
        assert!(!pending(true));
        assert!(matches!(
            plan(true)[2],
            GuestMount::Volume {
                initialize: true,
                ..
            }
        ));
        host.mounts[0] = Mount::volume("data", "/different");
        machine.update(&info.config, host).unwrap();
        assert!(pending(true));
    }
}
