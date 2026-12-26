//! Native interface lifecycle through the system network helper.
mod bridge;
mod vmnet;

use std::path::PathBuf;

pub use vmnet::{
    NetworkAttachmentManager, NetworkHelperTransport, NetworkInterfaceHandle, save_reported_subnets,
};

/// Inputs for one native interface. The network (when the machine joins
/// one) is resolved from the stored network ID, so its mode, subnet, IPv6
/// prefix and bridge interface come from the network record, never from a
/// copy on the machine.
pub(crate) struct NetworkAttachmentSpec {
    pub machine_id: String,
    pub network: Option<crate::VirtualNetwork>,
    pub state_dir: PathBuf,
}
