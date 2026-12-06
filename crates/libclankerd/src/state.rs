//! Machine state, following Docker's `State`.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MachineStatus {
    Created,
    Running,
    Restarting,
    Removing,
    Exited,
    /// The machine vanished without reporting an exit code.
    Dead,
}

impl std::fmt::Display for MachineStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            MachineStatus::Created => "created",
            MachineStatus::Running => "running",
            MachineStatus::Restarting => "restarting",
            MachineStatus::Removing => "removing",
            MachineStatus::Exited => "exited",
            MachineStatus::Dead => "dead",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineState {
    pub status: MachineStatus,
    /// Of the last run; `-1` when unknown (status `dead`).
    pub exit_code: i32,
    pub oom_killed: bool,
    /// Why the last start failed, if it did.
    pub error: String,
    /// Process id of the VMM helper while running.
    pub pid: Option<u32>,
    pub started_at: Option<SystemTime>,
    pub finished_at: Option<SystemTime>,
    /// Times the restart policy started the machine since it was last started
    /// by hand.
    #[serde(default)]
    pub restart_count: u32,
}

impl MachineState {
    pub fn created() -> Self {
        MachineState {
            status: MachineStatus::Created,
            exit_code: 0,
            oom_killed: false,
            error: String::new(),
            pid: None,
            started_at: None,
            finished_at: None,
            restart_count: 0,
        }
    }
}

/// Result of [`crate::MachineHandle::wait`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitResult {
    pub exit_code: i32,
}
