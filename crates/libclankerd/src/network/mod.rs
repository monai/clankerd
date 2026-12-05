//! Native interface lifecycle through the system network helper.
mod bridge;
mod vmnet;

use crate::Result;
use std::path::PathBuf;

pub use vmnet::{NetworkAttachmentManager, NetworkHelperTransport, NetworkInterfaceHandle};

/// Inputs for one native interface.
pub(crate) struct NetworkAttachmentSpec {
    pub machine_id: String,
    pub host_config: crate::HostConfig,
    pub machine_dir: PathBuf,
}

pub(crate) fn validate_host_config(host: &crate::HostConfig) -> Result<()> {
    host.subnet.addresses()?;
    if let Some(prefix) = host.ipv6_prefix
        && (host.network_attachment_mode != crate::NetworkAttachmentMode::Shared
            || prefix.octets()[0] != 0xfd
            || u128::from(prefix) & u128::from(u64::MAX) != 0)
    {
        return Err(crate::Error::invalid_parameter(
            "native IPv6 prefix requires shared mode and an aligned fd00::/8 ULA /64",
        ));
    }
    Ok(())
}
