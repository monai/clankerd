#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

mod contract;
mod engine;
mod execute;
pub mod helper;
mod input;
mod layout;
mod parse;
pub mod results;

pub use contract::*;
pub use execute::{
    CommandResult, create, execute, finish_foreground, remove_foreground, run_detached,
};
pub use layout::{Layout, locate_layout};
