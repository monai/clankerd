//! On-disk persistence: `<state>/machines/<id>/{config.json,state.json}`.
//!
//! Writes are atomic (temp file + rename) so a crash never leaves a torn record.
//! Callers serialise read-modify-write cycles themselves.

use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::PullPolicy;
use crate::config::{HostConfig, MachineConfig, NetworkSelection};
use crate::error::{Error, Result};
use crate::image_config::ImageConfig;
use crate::mount::StoredMount;
use crate::state::MachineState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineRecord {
    pub id: String,
    pub name: String,
    pub created: SystemTime,
    pub config: MachineConfig,
    pub(crate) host_config: StoredHostConfig,
    /// Digest the image reference was pinned to at create time (`sha256:...`);
    /// empty when the engine has no image cache.
    pub image_id: String,
    /// What the caller asked for, before merging the image's defaults.
    pub requested: MachineConfig,
    /// The image's runtime defaults at create time (`None` without an image cache).
    pub image_config: Option<ImageConfig>,
}

/// The saved form of [`HostConfig`]. It holds only the resolved network's
/// ID; the network's subnet and IPv6 prefix are read from the network
/// record itself. `Default` in a public config is resolved to a reference
/// by `VirtualNetworkStore::assign` before storage, so it never appears here.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct StoredHostConfig {
    /// The machine's one network field: a virtual network's ID, or null
    /// when it has no network.
    pub(crate) network_id: Option<String>,
    pub(crate) cpus: Option<u32>,
    pub(crate) memory: Option<u64>,
    pub(crate) mounts: Vec<StoredMount>,
    pub(crate) socket_bindings: Vec<clankerd_proto::tunnel::SocketBinding>,
    pub(crate) pull_policy: PullPolicy,
}

impl StoredHostConfig {
    pub(crate) fn replace(&mut self, config: HostConfig) {
        let HostConfig {
            network,
            cpus,
            memory,
            mounts,
            socket_bindings,
            pull_policy,
        } = config;
        *self = Self {
            network_id: match network {
                NetworkSelection::Reference(id) => Some(id),
                NetworkSelection::Default | NetworkSelection::None => None,
            },
            cpus,
            memory,
            mounts: StoredMount::reconcile(mounts, &self.mounts),
            socket_bindings,
            pull_policy,
        };
    }

    pub(crate) fn into_public(self) -> HostConfig {
        HostConfig {
            network: match self.network_id {
                Some(id) => NetworkSelection::Reference(id),
                None => NetworkSelection::None,
            },
            cpus: self.cpus,
            memory: self.memory,
            mounts: self
                .mounts
                .into_iter()
                .map(StoredMount::into_public)
                .collect(),
            socket_bindings: self.socket_bindings,
            pull_policy: self.pull_policy,
        }
    }
}

impl From<HostConfig> for StoredHostConfig {
    fn from(config: HostConfig) -> Self {
        let mut stored = Self::default();
        stored.replace(config);
        stored
    }
}

/// Store version written to `<state-dir>/store-version` by [`Store::open`].
/// A binary opens only a store of exactly this version; there is no migration.
pub const STORE_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct Store {
    machines: PathBuf,
    volumes: PathBuf,
}

/// Serializes lifecycle transitions across library instances and processes.
pub(crate) struct LifecycleLock {
    _file: fs::File,
}

impl LifecycleLock {
    pub(crate) fn acquire(dir: &Path, create: bool) -> Result<Self> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(create)
            .truncate(false)
            .mode(0o600)
            .open(dir.join("lifecycle.lock"))
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    Error::not_found(format!("no such machine: {}", dir.display()))
                } else {
                    error.into()
                }
            })?;
        loop {
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok(Self { _file: file });
            }
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted {
                return Err(error.into());
            }
        }
    }
}

impl Store {
    pub fn open(state_dir: &Path) -> Result<Self> {
        let machines = state_dir.join("machines");
        fs::create_dir_all(&machines)?;
        let version_path = state_dir.join("store-version");
        match fs::read_to_string(&version_path) {
            Ok(text) => {
                let recorded: u32 = text.trim().parse().map_err(|_| {
                    Error::system(format!(
                        "{}: invalid store version: {:?}",
                        version_path.display(),
                        text.trim()
                    ))
                })?;
                if recorded != STORE_VERSION {
                    return Err(Error::system(format!(
                        "store version mismatch: store is version {recorded}, \
                         this binary requires version {STORE_VERSION}"
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                write_atomic(&version_path, format!("{STORE_VERSION}\n").as_bytes())?;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(Store {
            machines,
            volumes: state_dir.join("volumes"),
        })
    }

    pub(crate) fn networks_dir(&self) -> PathBuf {
        self.state_dir().join("networks")
    }
    pub(crate) fn state_dir(&self) -> PathBuf {
        self.machines.parent().unwrap().to_path_buf()
    }

    /// `<state>/volumes`, holding one directory per named volume.
    pub fn volumes_dir(&self) -> &Path {
        &self.volumes
    }

    pub fn machine_dir(&self, id: &str) -> PathBuf {
        self.machines.join(id)
    }

    pub(crate) fn lock_lifecycle(&self, id: &str) -> Result<LifecycleLock> {
        LifecycleLock::acquire(&self.machine_dir(id), true)
    }

    pub(crate) fn lock_existing_lifecycle(&self, id: &str) -> Result<LifecycleLock> {
        LifecycleLock::acquire(&self.machine_dir(id), false)
    }

    pub fn ids(&self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.machines)? {
            let entry = entry?;
            if entry.path().join("config.json").is_file() {
                ids.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        ids.sort();
        Ok(ids)
    }

    pub fn create(&self, record: &MachineRecord, state: &MachineState) -> Result<()> {
        let dir = self.machine_dir(&record.id);
        fs::create_dir_all(&dir)?;
        write_json(&dir.join("config.json"), record)?;
        self.save_state(&record.id, state)
    }

    /// Replaces the machine's record (config.json) atomically.
    pub fn save_record(&self, record: &MachineRecord) -> Result<()> {
        write_json(&self.machine_dir(&record.id).join("config.json"), record)
    }

    pub fn load(&self, id: &str) -> Result<(MachineRecord, MachineState)> {
        let dir = self.machine_dir(id);
        Ok((
            read_json(&dir.join("config.json"), id)?,
            read_json(&dir.join("state.json"), id)?,
        ))
    }

    pub fn load_state(&self, id: &str) -> Result<MachineState> {
        read_json(&self.machine_dir(id).join("state.json"), id)
    }

    pub fn save_state(&self, id: &str, state: &MachineState) -> Result<()> {
        write_json(&self.machine_dir(id).join("state.json"), state)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        fs::remove_dir_all(self.machine_dir(id))?;
        Ok(())
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

/// Replaces `path` with `bytes` atomically: readers see the old or the new
/// content, never a partial file. The temp file name is unique per writer, so
/// concurrent writers (other threads, or another process over the same
/// directory) never share one.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "tmp.{}.{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let write = || -> std::io::Result<()> {
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path, id: &str) -> Result<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| Error::system(format!("{}: data conversion failed: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(Error::not_found(format!("no such machine: {id}")))
        }
        Err(e) => Err(Error::system(format!("{}: {e}", path.display()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn store_version_mismatch_names_both_versions_higher_and_lower() {
        let dir = tempfile::tempdir().unwrap();
        Store::open(dir.path()).unwrap();
        let version_path = dir.path().join("store-version");
        assert_eq!(
            fs::read_to_string(&version_path).unwrap().trim(),
            STORE_VERSION.to_string()
        );
        for recorded in [STORE_VERSION + 1, STORE_VERSION - 1] {
            fs::write(&version_path, format!("{recorded}\n")).unwrap();
            let error = Store::open(dir.path()).unwrap_err();
            assert!(
                error.message().contains(&recorded.to_string())
                    && error.message().contains(&STORE_VERSION.to_string()),
                "error {error:?} should name recorded {recorded} and binary {STORE_VERSION}"
            );
        }
    }

    #[test]
    fn state_reads_never_see_a_torn_write_from_concurrent_writers() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let record = MachineRecord {
            id: "a".repeat(64),
            name: "n".into(),
            created: SystemTime::now(),
            config: MachineConfig::default(),
            host_config: StoredHostConfig::default(),
            image_id: String::new(),
            requested: MachineConfig::default(),
            image_config: None,
        };
        store.create(&record, &MachineState::created()).unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let writers: Vec<_> = (0..2)
            .map(|_| {
                let (store, id, stop) = (store.clone(), record.id.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut state = MachineState::created();
                    state.error = "x".repeat(4096);
                    while !stop.load(Ordering::Relaxed) {
                        store.save_state(&id, &state).unwrap();
                    }
                })
            })
            .collect();
        for _ in 0..3000 {
            store.load_state(&record.id).expect("a whole state record");
        }
        stop.store(true, Ordering::Relaxed);
        for w in writers {
            w.join().unwrap();
        }
    }
}
