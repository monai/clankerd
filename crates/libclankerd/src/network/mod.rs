//! Native interface lifecycle through the system network helper.
mod bridge;
mod vmnet;

use crate::Result;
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

/// Validates the network choice of a public host config. The network's own
/// rules (subnet, IPv6 prefix, bridge interface) are checked when the
/// network is created.
pub(crate) fn validate_host_config(host: &crate::HostConfig) -> Result<()> {
    if let crate::NetworkSelection::Reference(reference) = &host.network
        && reference.is_empty()
    {
        return Err(crate::Error::invalid_parameter(
            "network reference is empty",
        ));
    }
    Ok(())
}
