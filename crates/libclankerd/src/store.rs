//! On-disk persistence: `<state>/machines/<id>/{config.json,state.json}`.
//!
//! Writes are atomic (temp file + rename) so a crash never leaves a torn record.
//! A machine appears and disappears with one directory rename, so readers see
//! it complete or not at all.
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

    /// Machines being created or removed are hidden (`.creating-<id>`,
    /// `.removing-<id>`) and not listed.
    pub fn ids(&self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.machines)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with('.') && entry.path().join("config.json").is_file() {
                ids.push(name);
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Every machine with its record and state.
    pub fn machines(&self) -> Result<Vec<(MachineRecord, MachineState)>> {
        self.read_each(|id| self.load(id))
    }

    /// Every machine's id and state.
    pub fn states(&self) -> Result<Vec<(String, MachineState)>> {
        self.read_each(|id| Ok((id.to_owned(), self.load_state(id)?)))
    }

    /// Skips machines removed between reading the directory and reading
    /// the machine.
    fn read_each<T>(&self, read: impl Fn(&str) -> Result<T>) -> Result<Vec<T>> {
        let mut out = Vec::new();
        for id in self.ids()? {
            match read(&id) {
                Ok(item) => out.push(item),
                Err(error) if error.kind() == crate::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(out)
    }

    /// Builds the machine in a hidden directory (`populate` adds files such as
    /// the root disk), then renames it into place.
    pub fn create(
        &self,
        record: &MachineRecord,
        state: &MachineState,
        populate: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let staging = self.machines.join(format!(".creating-{}", record.id));
        let build = || -> Result<()> {
            fs::create_dir(&staging)?;
            write_json(&staging.join("config.json"), record)?;
            write_json(&staging.join("state.json"), state)?;
            populate(&staging)?;
            fs::rename(&staging, self.machine_dir(&record.id))?;
            Ok(())
        };
        build().inspect_err(|_| {
            let _ = fs::remove_dir_all(&staging);
        })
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

    /// Renames the machine out of sight, then deletes its files.
    pub fn remove(&self, id: &str) -> Result<()> {
        let trash = self.machines.join(format!(".removing-{id}"));
        fs::rename(self.machine_dir(id), &trash).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::not_found(format!("no such machine: {id}"))
            } else {
                error.into()
            }
        })?;
        fs::remove_dir_all(&trash)?;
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
        store
            .create(&record, &MachineState::created(), |_| Ok(()))
            .unwrap();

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
