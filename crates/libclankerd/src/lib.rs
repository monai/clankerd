//! libclankerd: the machine library (Docker Engine API naming).
//!
//! A *machine* is one Linux VM. [`Engine`] is the entry point: it creates,
//! looks up and lists machines; [`MachineHandle`] provides `inspect`, `start`,
//! `wait` and `remove`.
//!
//! Module layout (one concern each; later tickets add modules, they do not
//! reshape these):
//!
//! * `engine`: [`Engine`], [`EngineConfig`], shared internal state.
//! * `machine`: [`MachineHandle`] and the start/monitor/reattach lifecycle.
//! * `config`: [`MachineConfig`] (what runs) and [`HostConfig`] (how it is hosted).
//! * `state`: [`MachineState`], [`MachineStatus`], [`WaitResult`].
//! * `image_config`: the OCI image config and Docker's merge rules over it;
//!   `images`: the image cache (pull, list, resolve); `merge`: layers to one tar;
//!   `rootdisk`: base disk building and per-machine clones.
//! * `events`: the events stream ([`Events`], [`MachineEvent`]).
//! * `clockwatch`: notices the host sleeping and resyncs guest clocks (private).
//! * `store`: atomic on-disk persistence of config and state (private).
//! * `exec`: [`Exec`] lifecycle (create, start, resize, kill, inspect) and its streams.
//! * `guest`: host-side varlink client for clankerd-guestd (private).
//! * [`vmm`]: the [`Vmm`] trait and its implementations; the only seam tests fake.
//! * `tunnel`: Unix socket bindings.
//! * `error`: [`Error`] and [`ErrorKind`] (Docker's kinds).
//!
//! Machines outlive the process that started them: state lives on disk, the
//! VMM runs in its own process group, and [`Engine::new`] reattaches.
//!
//! With VmspawnVmm, forwarding is owned by the helper and controlled through
//! a host-only Unix socket, so configured bindings survive the starter.

mod clockwatch;
mod config;
mod digest;
mod engine;
mod generated_id;
#[cfg(not(clankerd_stable))]
mod internal_fake_guestd;
#[cfg(not(clankerd_stable))]
mod internal_fake_populator;
pub use generated_id::short_generated_id;
mod error;
mod events;
mod exec;
pub mod forwarding;
mod guest;
mod image_config;
mod images;
mod machine;
mod merge;
mod mount;
pub mod network;
mod networks;
mod rootdisk;
mod signal;
mod state;
mod store;
mod tunnel;
pub mod vmm;
mod vmspawn_populator;
mod volumes;

pub use clankerd_network_ipc::NetworkAttachmentMode;
pub use clankerd_network_ipc::channel;
pub use clankerd_proto::guest::WorkloadState;
pub use config::{
    DEFAULT_CPUS, DEFAULT_MEMORY, HostConfig, MachineConfig, NetworkSelection, PullPolicy,
    SocketBinding, Subnet,
};
pub use engine::{Engine, EngineConfig, ROOT_DISK};
pub use error::{Error, ErrorKind, Result};
pub use events::{EventAction, Events, MachineEvent};
pub use exec::{
    Exec, ExecCapture, ExecConfig, ExecOutput, ExecState, ExecStatus, ExecStdin, ExecStreams,
    INHERIT_WORKING_DIR,
};
pub use image_config::ImageConfig;
pub use images::{ImageInfo, LayerInfo, short_image_id};
#[cfg(not(clankerd_stable))]
pub use internal_fake_guestd::run_internal_fake_guest;
#[cfg(not(clankerd_stable))]
pub use internal_fake_populator::InternalFakePopulator;
pub use machine::{MachineHandle, MachineInfo, MachineSummary};
pub use mount::{BindSemantics, Mount, parse_size};
pub use rootdisk::{BaseDiskPopulator, InternalLocalGuestdPopulator};
pub use signal::parse_signal;
pub use state::{MachineState, MachineStatus, WaitResult};
pub use tunnel::GuestBinding;
#[cfg(not(clankerd_stable))]
pub use vmm::InternalFakeVmm;
pub use vmm::Vmm;
pub use vmspawn_populator::VmspawnPopulator;
pub use volumes::{DEFAULT_SIZE as DEFAULT_VOLUME_SIZE, MIN_SIZE as MIN_VOLUME_SIZE, VolumeInfo};

pub use networks::{FamilyPart, VirtualNetwork, VirtualNetworkMode};

mod guest_management_environment;
