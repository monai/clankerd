//! `Machine`: a handle on one machine, plus the start/monitor lifecycle.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use clankerd_proto::guest::{
    AttachParams, Clock, Event, METHOD_ATTACH, METHOD_KILL, METHOD_SET_CLOCK, METHOD_SHUTDOWN,
    NetworkConfig, ResizeParams, ShutdownParams, SignalParams, Workload,
};
use serde::Serialize;

use crate::config::{HostConfig, MachineConfig};
use crate::engine::Inner;
use crate::error::{Error, ErrorKind, Result};
use crate::events::EventAction;
use crate::exec::{Exec, ExecConfig, ExecStreams};
use crate::guest::{self, EventStream, Next};
use crate::image_config::ImageConfig;
use crate::state::{MachineState, Status, WaitResult};
use crate::tunnel::{GuestBinding, MachineTunnels};
use crate::vmm::BootSpec;
use crate::volumes::VolumeStore;

/// Who starts a machine.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StartKind {
    /// `Machine::start`: a fresh run, the restart count begins again.
    Requested,
    RequestedAttached,
    /// The restart policy.
    PolicyRestart,
}

/// What `wait_until` waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WaitFor {
    /// The current run ending.
    RunEnd,
    /// The machine being done, with no restart pending.
    Settled,
}

/// How `start_tunnels` treats the guest side.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tunnels {
    /// A fresh boot: open every listener.
    Open,
    /// Reattach: the guest still holds its listeners.
    Reattach,
}

#[derive(Debug, Clone, Serialize)]
pub struct MachineSummary {
    pub id: String,
    pub name: String,
    pub created: SystemTime,
    pub config: MachineConfig,
    pub host_config: HostConfig,
    pub image_id: String,
    pub image_config: Option<ImageConfig>,
    pub state: MachineState,
    pub network: Option<clankerd_proto::guest::NetworkStatus>,
}

/// Everything `inspect` reports: the creation-time record plus current state.
#[derive(Debug, Clone, Serialize)]
pub struct MachineInfo {
    pub id: String,
    pub name: String,
    pub created: SystemTime,
    pub config: MachineConfig,
    pub host_config: HostConfig,
    /// Digest the image was pinned to when the machine was created.
    pub image_id: String,
    /// The image's runtime defaults the configuration above was merged over.
    pub image_config: Option<ImageConfig>,
    pub state: MachineState,
    pub workload: Option<clankerd_proto::guest::WorkloadState>,
    pub network: Option<clankerd_proto::guest::NetworkStatus>,
}

/// File in the machine directory that receives the console output.
pub const CONSOLE_LOG: &str = "console.log";

/// A handle on a machine. Cheap to clone; dropping it never stops the machine.
#[derive(Clone)]
pub struct Machine {
    inner: Arc<Inner>,
    id: String,
}

impl Machine {
    pub(crate) fn new(inner: Arc<Inner>, id: String) -> Self {
        Machine { inner, id }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn inspect(&self) -> Result<MachineInfo> {
        let MachineSummary {
            id,
            name,
            created,
            config,
            host_config,
            image_id,
            image_config,
            state,
            network,
        } = self.summary()?;
        let workload = match state.status {
            Status::Running => self.recorded_workload().or_else(|| {
                guest::call(
                    &self.inner.socket_path(&self.id),
                    clankerd_proto::guest::METHOD_WORKLOAD_STATE,
                    &serde_json::json!({}),
                    Some(Instant::now() + Duration::from_secs(2)),
                )
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
            }),
            Status::Exited | Status::Dead => self.recorded_workload(),
            _ => None,
        };
        Ok(MachineInfo {
            id,
            name,
            created,
            config,
            host_config,
            image_id,
            image_config,
            state,
            network,
            workload,
        })
    }

    pub(crate) fn summary(&self) -> Result<MachineSummary> {
        let (record, state) = self.inner.store.load(&self.id)?;
        let mut network: Option<clankerd_proto::guest::NetworkStatus> =
            if state.status == Status::Running && self.inner.net.is_some() {
                guest::call(
                    &self.inner.socket_path(&self.id),
                    clankerd_proto::guest::METHOD_NETWORK_STATUS,
                    &serde_json::json!({}),
                    Some(Instant::now() + std::time::Duration::from_secs(2)),
                )
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
            } else {
                None
            };
        if let (Some(network), Some(native)) = (&mut network, &self.inner.net)
            && !native.connected(&self.inner.net_spec(&self.id))
        {
            for family in [&mut network.ipv4, &mut network.ipv6] {
                family.local_available = false;
                family.external = clankerd_proto::guest::ExternalConnectivity::Unavailable;
                family.probe = None;
            }
            network.ready = false;
            network.diagnostic = "native Ethernet attachment is unavailable; restart the VM to restore networking; vsock management remains independent".into();
        }
        Ok(MachineSummary {
            id: record.id,
            name: record.name,
            created: record.created,
            config: record.config,
            host_config: record.host_config,
            image_id: record.image_id,
            image_config: record.image_config,
            state,
            network,
        })
    }

    fn recorded_workload(&self) -> Option<clankerd_proto::guest::WorkloadState> {
        let exit = self.inner.store.machine_dir(&self.id).join("exit");
        read_exit_file(&exit)
            .map(|exit_code| clankerd_proto::guest::WorkloadState::Exited { exit_code })
    }

    /// Boots the machine and returns once the guest reported ready.
    /// Fails with `Unavailable` if it does not within the engine's start timeout.
    pub fn start(&self) -> Result<()> {
        self.start_with(StartKind::Requested)
    }

    /// Starts and reserves the main attachment, including output from a command that exits immediately.
    pub fn start_attached(&self, size: Option<(u16, u16)>) -> Result<ExecStreams> {
        self.start_with(StartKind::RequestedAttached)?;
        self.attach_streams(size, true)
    }

    /// A [`StartKind::PolicyRestart`] only proceeds while the machine is still
    /// waiting for that restart.
    fn start_with(&self, kind: StartKind) -> Result<()> {
        let _lifecycle = self.inner.store.lock_lifecycle(&self.id)?;
        let restart = kind == StartKind::PolicyRestart;
        let info = self.inspect()?;
        {
            let mut starting = self.inner.lock();
            let status = self.inner.store.load_state(&self.id)?.status;
            let busy = status == Status::Running
                || starting.contains(&self.id)
                || (!restart && status == Status::Restarting);
            // A restart whose machine was stopped or removed meanwhile is off.
            let cancelled = restart && status != Status::Restarting;
            if busy || cancelled {
                if restart {
                    return Ok(());
                }
                return Err(Error::conflict(format!(
                    "machine {} is already running",
                    info.name
                )));
            }
            if !restart {
                self.inner.stopped().remove(&self.id);
            }
            for name in crate::mount::volume_names(&info.host_config.mounts) {
                self.check_volume_free(&starting, name)?;
            }
            starting.insert(self.id.clone());
        }
        let result = self.boot(&info, kind);
        self.inner.lock().remove(&self.id);
        self.inner.changed.notify_all();
        result
    }

    /// A volume is one filesystem: only one machine may run on it at a time.
    fn check_volume_free(
        &self,
        starting: &std::collections::HashSet<String>,
        volume: &str,
    ) -> Result<()> {
        for id in self.inner.store.ids()? {
            if id == self.id {
                continue;
            }
            let Ok((record, state)) = self.inner.store.load(&id) else {
                continue;
            };
            let busy = state.status == Status::Running || starting.contains(&id);
            if busy
                && crate::mount::volume_names(&record.host_config.mounts).any(|name| name == volume)
            {
                return Err(Error::conflict(format!(
                    "volume \"{volume}\" is in use by running machine {}",
                    record.name
                )));
            }
        }
        Ok(())
    }

    fn boot(&self, info: &MachineInfo, kind: StartKind) -> Result<()> {
        let dir = self.inner.store.machine_dir(&self.id);
        let exit_file = dir.join("exit");
        let socket = self.inner.socket_path(&self.id);
        let _ = fs::remove_file(&exit_file);
        let _ = fs::remove_file(dir.join("shutdown-request"));
        let _ = fs::remove_file(dir.join("kill-request"));

        let root_disk = Some(dir.join(crate::engine::ROOT_DISK)).filter(|d| d.exists());
        // Grows the volume file if its size increased; binds are checked here.
        let plan = crate::mount::plan(
            &VolumeStore::new(self.inner.store.volumes_dir()),
            &info.host_config.mounts,
            root_disk.is_some(),
        )?;
        let mut argv = info.config.entrypoint.clone();
        argv.extend(info.config.cmd.iter().cloned());
        let net = match &self.inner.net {
            Some(native) => Some(native.start(&self.inner.net_spec(&self.id)).inspect_err(
                |err| {
                    let _ = self
                        .inner
                        .update_state(&self.id, |s| s.error = err.message().to_owned());
                },
            )?),
            None => None,
        };
        let spec = BootSpec {
            forwarding: clankerd_proto::spawn::ForwardingConfig {
                control_socket: socket.with_extension("tunnels"),
                socket_bindings: info.host_config.socket_bindings.clone(),
            },
            machine_id: self.id.clone(),
            dir,
            root_disk,
            guest_socket: socket.clone(),
            host_socket: self.inner.host_socket_path(&self.id),
            exit_file: exit_file.clone(),
            workload: Workload {
                expect_attach: kind == StartKind::RequestedAttached,
                argv,
                env: info.config.env.clone(),
                working_dir: info.config.working_dir.clone(),
                user: info.config.user.clone(),
                clock: Some(Clock::now()),
                mounts: plan.guest,
                network: net.as_ref().map(|_| NetworkConfig {
                    interface: "eth0".into(),
                    hostname: crate::short_generated_id(&self.id).to_owned(),
                    probe_endpoints: None,
                }),
                tty: info.config.tty,
                open_stdin: info.config.open_stdin,
            },
            cpus: info.host_config.cpus,
            memory: info.host_config.memory,
            volume_disks: plan.volume_disks,
            shares: plan.shares,
            net,
        };

        let fail = |err: Error| {
            let _ = self
                .inner
                .update_state(&self.id, |s| s.error = err.message().to_owned());
            err
        };
        let handle = self.inner.vmm.boot(&spec).map_err(|err| {
            let _ = self.inner.stop_net(&self.id);
            fail(err)
        })?;
        let alive = || self.inner.vmm.check_alive(&spec, &handle);
        let ready = match wait_ready(&socket, &exit_file, self.inner.start_timeout, &alive) {
            Ok(r) => r,
            Err(err) => {
                kill_group(handle.pid);
                let _ = self.inner.stop_net(&self.id);
                let _ = fs::remove_file(&socket);
                return Err(fail(err));
            }
        };

        if matches!(ready, Ready::Stream(_))
            && let Err(err) = start_tunnels(&self.inner, &self.id, &info.host_config, Tunnels::Open)
        {
            kill_group(handle.pid);
            let _ = self.inner.stop_net(&self.id);
            self.inner.drop_tunnels(&self.id);
            let _ = fs::remove_file(&socket);
            return Err(fail(err));
        }
        self.inner.update_state(&self.id, |s| {
            s.status = Status::Running;
            s.pid = Some(handle.pid);
            s.error.clear();
            s.exit_code = 0;
            s.started_at = Some(SystemTime::now());
            s.finished_at = None;
            if kind != StartKind::PolicyRestart {
                s.restart_count = 0;
            }
        })?;
        self.inner.emit(&self.id, EventAction::Started, None);
        if let Err(error) = guest::call(
            &socket,
            clankerd_proto::guest::METHOD_STARTUP_COMPLETE,
            &serde_json::json!({}),
            None,
        ) && read_exit_file(&exit_file).is_none()
        {
            kill_group(handle.pid);
            let _ = self.inner.stop_net(&self.id);
            self.inner.drop_tunnels(&self.id);
            let _ = fs::remove_file(&socket);
            self.inner.update_state(&self.id, |s| {
                s.status = Status::Dead;
                s.pid = None;
                s.exit_code = -1;
                s.finished_at = Some(SystemTime::now());
                s.error = error.message().to_owned();
            })?;
            self.inner.emit(&self.id, EventAction::Exited, Some(-1));
            return Err(fail(error));
        }
        spawn_monitor(self.inner.clone(), self.id.clone(), ready, Some(handle.pid));
        Ok(())
    }

    /// Replaces the host configuration of a machine that is not running:
    /// resources, mounts, ports and policies. `config` must equal the
    /// machine's current [`MachineConfig`]: it is immutable, and a difference
    /// fails with `InvalidParameter` naming each field that cannot change
    /// (use [`Machine::change_image`] to move to another image). Nothing is
    /// applied on failure.
    pub fn update(&self, config: &MachineConfig, mut host_config: HostConfig) -> Result<()> {
        crate::tunnel::validate_host_config(&host_config)?;
        crate::config::validate_bridge_config(&host_config)?;
        crate::net::validate_host_config(&host_config)?;
        crate::mount::validate(&host_config.mounts)?;
        let networks = crate::networks::Networks::lock(&self.inner.store)?;
        let _lifecycle = self.inner.store.lock_lifecycle(&self.id)?;
        let starting = self.inner.lock();
        let (mut record, state) = self.inner.store.load(&self.id)?;
        let immutable = record.config.differing_fields(config);
        if !immutable.is_empty() {
            return Err(Error::invalid_parameter(format!(
                "cannot update immutable fields: {}",
                immutable.join(", ")
            )));
        }
        if matches!(state.status, Status::Running | Status::Restarting)
            || starting.contains(&self.id)
        {
            return Err(Error::conflict(format!(
                "cannot update machine {}: it is running; stop it first",
                record.name
            )));
        }
        networks.assign(&mut host_config)?;
        let new_volumes = crate::mount::ensure_volume(
            &VolumeStore::new(self.inner.store.volumes_dir()),
            &host_config.mounts,
        )?;
        record.host_config = host_config;
        if let Err(error) = self.inner.store.save_record(&record) {
            let volumes = VolumeStore::new(self.inner.store.volumes_dir());
            for name in new_volumes {
                let _ = volumes.remove(&name);
            }
            return Err(error);
        }
        self.inner
            .emit_named(&self.id, record.name, EventAction::Updated, None);
        Ok(())
    }

    /// Moves a machine that is not running to another image: the root disk is
    /// rebuilt from the new image's cached base (pulled per the machine's pull
    /// policy) and what the machine runs is merged again over the new image's
    /// defaults. The volume is untouched.
    pub fn change_image(&self, reference: &str) -> Result<()> {
        if reference.is_empty() {
            return Err(Error::invalid_parameter("image is required"));
        }
        let host_config = self.inspect()?.host_config;
        let _image_lock = self
            .inner
            .images
            .as_ref()
            .map(crate::images::ImageStore::lock)
            .transpose()?;
        // Pulling and building can take minutes: before taking the machine lock.
        let (image, defaults, base) = self
            .inner
            .resolve_image(reference, host_config.pull_policy)?;
        let starting = self.inner.lock();
        let (mut record, state) = self.inner.store.load(&self.id)?;
        if matches!(state.status, Status::Running | Status::Restarting)
            || starting.contains(&self.id)
        {
            return Err(Error::conflict(format!(
                "cannot change the image of machine {}: it is running; stop it first",
                record.name
            )));
        }
        let mut requested = record
            .requested
            .clone()
            .unwrap_or_else(|| record.config.clone());
        requested.image = reference.to_owned();
        let config = defaults.merge(&requested)?;
        // Swap the disk in atomically, so a failure leaves the old one.
        let dir = self.inner.store.machine_dir(&self.id);
        let part = dir.join(format!("{}.new", crate::engine::ROOT_DISK));
        let _ = fs::remove_file(&part);
        crate::rootdisk::clone_file(&base, &part)?;
        if let Err(e) = fs::rename(&part, dir.join(crate::engine::ROOT_DISK)) {
            let _ = fs::remove_file(&part);
            return Err(e.into());
        }
        match fs::remove_file(dir.join(crate::rootdisk::ROOT_CAPACITY)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        record.config = config;
        record.requested = Some(requested);
        record.image_id = image.id;
        record.image_config = Some(defaults);
        self.inner.store.save_record(&record)?;
        self.inner
            .emit_named(&self.id, record.name, EventAction::Updated, None);
        Ok(())
    }

    /// Sets the guest's clock from the host's. The engine does this by itself
    /// when the host wakes from sleep; it is public for callers that know
    /// better. Fails with a conflict if the machine is not running.
    pub fn sync_clock(&self) -> Result<()> {
        let (record, state) = self.inner.store.load(&self.id)?;
        if state.status != Status::Running {
            return Err(Error::conflict(format!(
                "machine {} is not running",
                record.name
            )));
        }
        guest::call(
            &self.inner.socket_path(&self.id),
            METHOD_SET_CLOCK,
            &Clock::now(),
            None,
        )
        .map(|_| ())
    }

    /// Registers a command to run inside the running machine (Docker's exec create).
    pub fn exec_create(&self, config: ExecConfig) -> Result<Exec> {
        let (record, state) = self.inner.store.load(&self.id)?;
        if state.status != Status::Running {
            return Err(Error::conflict(format!(
                "machine {} is not running",
                record.name
            )));
        }
        Exec::create(self.inner.socket_path(&self.id), config)
    }

    /// Attaches to the machine's main process, like `docker attach`: its
    /// terminal (`tty`) or stdio (`open_stdin`) become the returned streams.
    /// Output from before the attach is replayed. Dropping the streams detaches
    /// without stopping the machine; the status arrives when the process exits.
    /// `size` is the terminal size `(rows, cols)` for a machine with a tty.
    pub fn attach(&self, size: Option<(u16, u16)>) -> Result<ExecStreams> {
        self.attach_streams(size, false)
    }

    fn attach_streams(&self, size: Option<(u16, u16)>, output_only: bool) -> Result<ExecStreams> {
        let (record, state) = self.inner.store.load(&self.id)?;
        if state.status != Status::Running {
            return Err(Error::conflict(format!(
                "machine {} is not running",
                record.name
            )));
        }
        if !output_only && !record.config.tty && !record.config.open_stdin {
            return Err(Error::conflict(format!(
                "machine {} was created without tty or open_stdin, so there is nothing to attach to",
                record.name
            )));
        }
        let reader = guest::upgrade(
            &self.inner.socket_path(&self.id),
            METHOD_ATTACH,
            &AttachParams {
                size: size.map(|(rows, cols)| ResizeParams {
                    id: String::new(),
                    rows,
                    cols,
                }),
            },
        )?;
        let mut streams = ExecStreams::open(reader, record.config.open_stdin)?;
        streams.acknowledge_workload_exit(self.inner.socket_path(&self.id));
        Ok(streams)
    }

    fn tunnels(&self) -> Result<Arc<MachineTunnels>> {
        self.inner
            .tunnels()
            .get(&self.id)
            .cloned()
            .ok_or_else(|| Error::conflict("machine is not running"))
    }

    /// Exposes the host unix socket `host_path` at `guest_path` inside the guest.
    /// Dropping the handle removes it.
    pub fn bind_socket(
        &self,
        guest_path: impl AsRef<Path>,
        host_path: impl AsRef<Path>,
    ) -> Result<GuestBinding> {
        let (g, h) = (guest_path.as_ref(), host_path.as_ref());
        if !g.is_absolute() || !h.is_absolute() {
            return Err(Error::invalid_parameter(
                "socket binding paths must be absolute",
            ));
        }
        self.tunnels()?.bind_socket(g, h)
    }

    /// Waits for the OCI entrypoint/command to finish, without stopping the machine.
    /// If the machine ends first, returns its recorded exit status.
    pub fn wait_workload(&self) -> Result<WaitResult> {
        let exit_file = self.inner.store.machine_dir(&self.id).join("exit");
        loop {
            if let Some(exit_code) = read_exit_file(&exit_file) {
                return Ok(WaitResult { exit_code });
            }
            let state = self.inner.store.load_state(&self.id)?;
            if !matches!(state.status, Status::Running | Status::Restarting) {
                return Ok(WaitResult {
                    exit_code: state.exit_code,
                });
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Blocks until the machine is not running and returns its exit code.
    /// Returns immediately for a machine that never started.
    pub fn wait(&self) -> Result<WaitResult> {
        Ok(self
            .wait_until(None, WaitFor::Settled)?
            .expect("waiting without a deadline ends with a result"))
    }

    /// Like [`Machine::wait`], giving up with `None` at `deadline`.
    ///
    /// With [`WaitFor::Settled`] it also waits out restarts: the machine is done
    /// only when no restart policy is about to start it again. With
    /// [`WaitFor::RunEnd`] a run ending is enough.
    fn wait_until(&self, deadline: Option<Instant>, what: WaitFor) -> Result<Option<WaitResult>> {
        let mut starting = self.inner.lock();
        loop {
            let state = self.inner.store.load_state(&self.id)?;
            let over = state.status != Status::Running
                && !(what == WaitFor::Settled && state.status == Status::Restarting);
            if over && !starting.contains(&self.id) {
                return Ok(Some(WaitResult {
                    exit_code: state.exit_code,
                }));
            }
            let mut nap = Duration::from_millis(500);
            if let Some(deadline) = deadline {
                match deadline.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => nap = nap.min(left),
                    _ => return Ok(None),
                }
            }
            starting = self
                .inner
                .changed
                .wait_timeout(starting, nap)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Stops the machine gracefully: guestd signals the workload (the stop
    /// signal of its config, SIGTERM by default),
    /// and once it exits stops the remaining processes, syncs, unmounts and
    /// powers off. If the machine is still running after `timeout` (or guestd
    /// cannot be reached) the VMM is killed. Stopping a machine that is not
    /// running succeeds.
    pub fn stop(&self, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        let (record, state) = self.inner.store.load(&self.id)?;
        match state.status {
            Status::Running => {}
            Status::Restarting => {
                // Waiting for a restart: stopping cancels it.
                self.inner.update_state(&self.id, |s| {
                    if s.status == Status::Restarting {
                        s.status = Status::Exited;
                    }
                })?;
                return Ok(());
            }
            _ => return self.inner.stop_net(&self.id),
        }
        if let Some(pid) = state.pid {
            fs::write(
                self.inner
                    .store
                    .machine_dir(&self.id)
                    .join("shutdown-request"),
                pid.to_string(),
            )?;
        }
        self.inner.stopped().insert(self.id.clone());
        let signal = Some(record.config.stop_signal.as_str())
            .filter(|s| !s.is_empty())
            .and_then(|s| crate::signal::parse_signal(s).ok())
            .unwrap_or(libc::SIGTERM);

        let asked = guest::call(
            &self.inner.socket_path(&self.id),
            METHOD_SHUTDOWN,
            &ShutdownParams { signal },
            Some(deadline),
        );
        if asked.is_ok() && self.wait_until(Some(deadline), WaitFor::RunEnd)?.is_some() {
            return self.inner.stop_net(&self.id);
        }

        match self.kill(libc::SIGKILL) {
            // It ended between the check and the kill.
            Err(e) if e.kind() == ErrorKind::Conflict => self.inner.stop_net(&self.id),
            other => other,
        }
    }

    /// Sends `signal` to the machine, like `docker kill`. SIGKILL ends the VMM
    /// at once and records exit code 137; any other signal is delivered to the
    /// workload by guestd. Fails with a conflict if the machine is not running.
    pub fn kill(&self, signal: i32) -> Result<()> {
        let (record, state) = self.inner.store.load(&self.id)?;
        let not_running = || {
            Error::conflict(format!(
                "cannot kill machine {}: it is not running",
                record.name
            ))
        };
        let pid = match (state.status, state.pid) {
            (Status::Running, Some(pid)) => pid,
            _ => return Err(not_running()),
        };
        if signal != libc::SIGKILL {
            return guest::call(
                &self.inner.socket_path(&self.id),
                METHOD_KILL,
                &SignalParams {
                    id: String::new(),
                    signal,
                },
                None,
            )
            .map(|_| ());
        }
        fs::write(
            self.inner.store.machine_dir(&self.id).join("kill-request"),
            pid.to_string(),
        )?;
        self.inner.emit(&self.id, EventAction::Killed, None);
        self.inner.forced().insert(self.id.clone());
        kill_group(pid);
        // The monitor records the end; return once it has.
        self.wait_until(
            Some(Instant::now() + Duration::from_secs(10)),
            WaitFor::RunEnd,
        )?;
        self.inner.forced().remove(&self.id);
        self.inner.stop_net(&self.id)
    }

    /// Everything the machine printed on its console (kernel, guestd and
    /// workload output) since it was created. Empty before the first start.
    pub fn logs(&self) -> Result<Vec<u8>> {
        // Existence check first so unknown ids report NotFound.
        self.inspect()?;
        match fs::read(self.inner.store.machine_dir(&self.id).join(CONSOLE_LOG)) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    /// Like [`Machine::remove`], and deletes all the machine's named volumes.
    /// Refuses (removing nothing) while another machine uses any of them.
    pub fn remove_with_volumes(&self, force: bool) -> Result<()> {
        let info = self.inspect()?;
        let volumes: Vec<_> = crate::mount::volume_names(&info.host_config.mounts).collect();
        for volume in &volumes {
            if let Some(other) =
                crate::volumes::users_of(&self.inner, volume, Some(&self.id))?.first()
            {
                return Err(Error::conflict(format!(
                    "volume \"{volume}\" is also used by machine {other}"
                )));
            }
        }
        self.remove(force)?;
        let store = VolumeStore::new(self.inner.store.volumes_dir());
        for volume in volumes {
            match store.remove(volume) {
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                other => other?,
            }
        }
        Ok(())
    }

    /// Deletes the machine and its state, keeping its named volumes. A running
    /// machine needs `force`.
    pub fn remove(&self, force: bool) -> Result<()> {
        let _lifecycle = self.inner.store.lock_lifecycle(&self.id)?;
        let mut starting = self.inner.lock();
        let (record, state) = self.inner.store.load(&self.id)?;
        if starting.contains(&self.id) {
            return Err(Error::conflict(format!(
                "machine {} is starting",
                record.name
            )));
        }
        if matches!(state.status, Status::Running | Status::Restarting) {
            if !force {
                return Err(Error::conflict(format!(
                    "cannot remove running machine {}: stop it first or use force",
                    record.name
                )));
            }
            if let Some(pid) = state.pid {
                kill_group(pid);
                wait_for_helper_exit(pid);
            }
        }
        self.inner.stop_net(&self.id)?;
        self.inner.drop_tunnels(&self.id);
        self.inner.store.remove(&self.id)?;
        self.inner
            .emit_named(&self.id, record.name, EventAction::Removed, None);
        let _ = fs::remove_file(self.inner.socket_path(&self.id));
        starting.remove(&self.id);
        self.inner.changed.notify_all();
        Ok(())
    }
}

/// Outcome of waiting for guestd after boot.
enum Ready {
    Stream(EventStream),
    /// The workload already ended; its exit code was recovered.
    Exited(i32),
}

fn read_exit_file(path: &Path) -> Option<i32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn wait_ready(
    socket: &Path,
    exit_file: &Path,
    timeout: Duration,
    alive: &dyn Fn() -> Result<()>,
) -> Result<Ready> {
    let deadline = Instant::now() + timeout;
    let timed_out = || {
        Error::unavailable(format!(
            "timed out after {timeout:?} waiting for the guest's ready event"
        ))
    };
    loop {
        if let Ok(mut stream) = EventStream::connect(socket) {
            match stream.next(Some(deadline)) {
                Next::Event(Event::Ready) => return Ok(Ready::Stream(stream)),
                Next::Event(Event::Exited { exit_code }) => return Ok(Ready::Exited(exit_code)),
                Next::TimedOut => return Err(timed_out()),
                Next::Closed => {}
            }
        }
        if let Some(code) = read_exit_file(exit_file) {
            return Ok(Ready::Exited(code));
        }
        alive()?;
        if Instant::now() >= deadline {
            return Err(timed_out());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Follows the guest's events until the workload exits, then records the result.
fn spawn_monitor(inner: Arc<Inner>, id: String, ready: Ready, run_pid: Option<u32>) {
    std::thread::spawn(move || {
        let exit_file = inner.store.machine_dir(&id).join("exit");
        let code = match ready {
            Ready::Exited(code) => Some(code),
            Ready::Stream(mut stream) => loop {
                match stream.next(None) {
                    Next::Event(Event::Exited { exit_code }) => break Some(exit_code),
                    Next::Event(Event::Ready) => {}
                    Next::Closed | Next::TimedOut => break read_exit_file(&exit_file),
                }
            },
        };

        // A completed workload leaves guestd alive. Machine state and host resources
        // change only when the VMM actually exits after shutdown or failure.
        if let Some(pid) = run_pid {
            wait_for_helper_exit(pid);
        }
        record_exit(&inner, &id, code, run_pid);
    });
}

fn wait_for_helper_exit(pid: u32) {
    loop {
        // SAFETY: signal zero only checks the helper's existence.
        let alive = pid > 0 && unsafe { libc::kill(pid as i32, 0) } == 0;
        if !alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Persists the end of a run. `None` means the guest vanished: status `dead`.
/// When the machine's restart policy asks for it the machine goes to
/// `restarting` instead and a restart is scheduled.
fn record_exit(inner: &Arc<Inner>, id: &str, code: Option<i32>, run_pid: Option<u32>) {
    let Ok(_lifecycle) = inner.store.lock_existing_lifecycle(id) else {
        return;
    };
    let Ok(state) = inner.store.load_state(id) else {
        return;
    };
    if state.status != Status::Running || state.pid != run_pid {
        return;
    }

    // Release host resources first: whoever sees the new state sees them gone.
    inner.drop_tunnels(id);
    let network_lost = inner
        .net
        .as_ref()
        .is_some_and(|net| !net.connected(&inner.net_spec(id)));
    let network_error = inner.stop_net(id).err();
    let _ = fs::remove_file(inner.socket_path(id));
    // Requests persist across independent CLI observers. A command's old exit
    // result cannot turn an unexpected VMM failure into a successful machine exit.
    let requested = |name: &str| {
        fs::read_to_string(inner.store.machine_dir(id).join(name))
            .ok()
            .and_then(|text| text.parse::<u32>().ok())
            .is_some_and(|pid| Some(pid) == run_pid)
    };
    let stopped_by_api = requested("shutdown-request") || inner.stopped().remove(id);
    let code = if requested("kill-request") || inner.forced().remove(id) {
        Some(137)
    } else if stopped_by_api {
        code
    } else {
        None
    };
    let policy = inner
        .store
        .load(id)
        .map(|(r, _)| r.host_config.restart_policy)
        .unwrap_or_default();
    let mut restart_in = None;
    let _ = inner.update_state(id, |s| {
        if s.status != Status::Running {
            return;
        }
        // Emitted under the state lock: whoever sees the new state (a waiter
        // that then removes the machine, say) sees this event first.
        inner.emit(id, EventAction::Exited, Some(code.unwrap_or(-1)));
        s.status = if code.is_some() {
            Status::Exited
        } else {
            Status::Dead
        };
        s.exit_code = code.unwrap_or(-1);
        s.pid = None;
        let now = SystemTime::now();
        s.finished_at = Some(now);
        if let Some(error) = &network_error {
            s.error = format!(
                "network cleanup failed: {error}; restart machine manually after helper recovery"
            );
        } else if network_lost && !stopped_by_api {
            s.error =
                "native network ownership lost; restart machine manually after helper recovery"
                    .into();
        }
        if !network_lost
            && network_error.is_none()
            && !stopped_by_api
            && policy.restarts(s.exit_code, s.restart_count)
        {
            // Docker's backoff: the delay doubles while runs are short.
            let ran = s
                .started_at
                .and_then(|t| now.duration_since(t).ok())
                .unwrap_or_default();
            let doublings = if ran >= STABLE_RUN {
                0
            } else {
                s.restart_count.min(9)
            };
            restart_in =
                Some((inner.restart_delay * 2u32.pow(doublings)).min(Duration::from_secs(60)));
            s.status = Status::Restarting;
            s.restart_count += 1;
            inner.emit(id, EventAction::Restarting, None);
        }
    });
    if let Some(delay) = restart_in {
        spawn_restarter(inner.clone(), id.to_owned(), delay);
    }
}

/// A run at least this long resets the restart backoff.
const STABLE_RUN: Duration = Duration::from_secs(10);

/// Starts the machine again after `delay`, unless it was stopped or removed
/// meanwhile.
fn spawn_restarter(inner: Arc<Inner>, id: String, delay: Duration) {
    std::thread::spawn(move || {
        let deadline = Instant::now() + delay;
        let mut guard = inner.lock();
        loop {
            match inner.store.load_state(&id) {
                Ok(s) if s.status == Status::Restarting => {}
                _ => return,
            }
            match deadline.checked_duration_since(Instant::now()) {
                Some(left) if !left.is_zero() => {
                    guard = inner
                        .changed
                        .wait_timeout(guard, left)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
                _ => break,
            }
        }
        drop(guard);
        if let Err(err) =
            Machine::new(inner.clone(), id.clone()).start_with(StartKind::PolicyRestart)
            && err.kind() != ErrorKind::NotFound
        {
            // Could not boot again: the machine stays down, with the reason.
            let _ = inner.update_state(&id, |s| {
                if s.status == Status::Restarting {
                    s.status = Status::Exited;
                    s.error = err.message().to_owned();
                }
            });
        }
    });
}

/// Starts the host side of the machine's tunnels and its configured bindings.
fn start_tunnels(inner: &Inner, id: &str, host: &HostConfig, mode: Tunnels) -> Result<()> {
    if inner.vmm.owns_forwarding() {
        let tunnels = MachineTunnels::remote(inner.socket_path(id).with_extension("tunnels"))?;
        inner.tunnels().insert(id.to_owned(), tunnels);
        return Ok(());
    }
    let tunnels = MachineTunnels::start(inner.socket_path(id), inner.host_socket_path(id))?;
    if mode == Tunnels::Open {
        tunnels.listen_configured(host)?;
    }
    inner.tunnels().insert(id.to_owned(), tunnels);
    Ok(())
}

/// Picks up a machine recorded as running by a previous process.
pub(crate) fn reattach(inner: &Arc<Inner>, id: &str) {
    let Ok(state) = inner.store.load_state(id) else {
        return;
    };
    if state.status == Status::Restarting {
        // The library went away during a restart delay: carry on.
        spawn_restarter(inner.clone(), id.to_owned(), inner.restart_delay);
        return;
    }
    if state.status != Status::Running {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    if let Ok(mut stream) = EventStream::connect(&inner.socket_path(id))
        && let Next::Event(Event::Ready) = stream.next(Some(deadline))
    {
        if let Ok((record, _)) = inner.store.load(id) {
            // Best effort: reconnect the Unix socket relay endpoint.
            let _ = start_tunnels(inner, id, &record.host_config, Tunnels::Reattach);
        }
        let _ = guest::call(
            &inner.socket_path(id),
            clankerd_proto::guest::METHOD_STARTUP_COMPLETE,
            &serde_json::json!({}),
            None,
        );
        spawn_monitor(
            inner.clone(),
            id.to_owned(),
            Ready::Stream(stream),
            state.pid,
        );
        return;
    }
    let code = read_exit_file(&inner.store.machine_dir(id).join("exit"));
    if code.is_none()
        && state
            .pid
            .is_some_and(|pid| inner.vmm.is_alive(&crate::vmm::BootHandle { pid }))
    {
        // A failed management reconnect says nothing about VMM/workload life.
        // Preserve its network resources and retry on the next engine reopen.
        return;
    }
    record_exit(inner, id, code, state.pid);
}

/// Forcefully ends the VMM helper and everything in its process group.
fn kill_group(pid: u32) {
    // SAFETY: plain signal delivery; a stale pid at worst fails with ESRCH.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
        libc::kill(pid as i32, libc::SIGKILL);
    }
}
