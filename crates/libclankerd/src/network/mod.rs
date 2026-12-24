//! Native interface lifecycle through the system network helper.
mod bridge;
mod vmnet;

use crate::Result;
use std::path::PathBuf;

pub use vmnet::{NetworkAttachmentManager, NetworkHelperTransport, NetworkInterfaceHandle};

/// Inputs for one native interface. The network (when the machine joins
/// one) is resolved from the stored network ID, so its subnet and IPv6
/// prefix come from the network record, never from a copy on the machine.
pub(crate) struct NetworkAttachmentSpec {
    pub machine_id: String,
    pub network: Option<crate::VirtualNetwork>,
    pub network_attachment_mode: crate::NetworkAttachmentMode,
    pub bridge_interface: Option<String>,
    pub machine_dir: PathBuf,
}

/// Validates the network choice of a public host config. The network's own
/// rules (subnet, IPv6 prefix) are checked when the network is created.
pub(crate) fn validate_host_config(host: &crate::HostConfig) -> Result<()> {
    if let crate::NetworkSelection::Reference(reference) = &host.network
        && reference.is_empty()
    {
        return Err(crate::Error::invalid_parameter(
            "network reference is empty",
        ));
    }
    if host.network_attachment_mode == crate::NetworkAttachmentMode::Bridged
        && matches!(host.network, crate::NetworkSelection::Reference(_))
    {
        return Err(crate::Error::invalid_parameter(
            "bridged attachment cannot join a virtual network",
        ));
    }
    Ok(())
}
