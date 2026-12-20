//! Persistent virtual networks; one process-shared lock protects membership and allocation.
use crate::store::{LifecycleLock, Store};
use crate::{Engine, Error, HostConfig, Ipv4Subnet, NetworkAttachmentMode, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VirtualNetworkMode {
    Shared,
    HostOnly,
}
impl std::str::FromStr for VirtualNetworkMode {
    type Err = String;
    fn from_str(text: &str) -> std::result::Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == text)
            .ok_or_else(|| "virtual network mode must be shared or host-only".into())
    }
}
impl VirtualNetworkMode {
    pub const ALL: [Self; 2] = [Self::Shared, Self::HostOnly];

    pub const fn as_str(self) -> &'static str {
        self.network_attachment_mode().as_str()
    }

    const fn network_attachment_mode(self) -> NetworkAttachmentMode {
        match self {
            Self::Shared => NetworkAttachmentMode::Shared,
            Self::HostOnly => NetworkAttachmentMode::HostOnly,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualNetwork {
    pub id: String,
    pub name: String,
    pub mode: VirtualNetworkMode,
    pub subnet: Ipv4Subnet,
    pub ipv6_prefix: Option<std::net::Ipv6Addr>,
    pub created: SystemTime,
}

impl VirtualNetwork {
    fn validate(&self) -> Result<()> {
        match (self.mode, self.ipv6_prefix) {
            (VirtualNetworkMode::Shared, Some(prefix))
                if prefix.octets()[0] == 0xfd && u128::from(prefix) & u128::from(u64::MAX) == 0 =>
            {
                Ok(())
            }
            (VirtualNetworkMode::HostOnly, None) => Ok(()),
            _ => Err(Error::invalid_parameter(
                "network mode requires a persisted shared ULA /64 or no host-only prefix",
            )),
        }
    }

    /// Select this resource's membership and addressing, preserving unrelated host settings.
    /// Persist the result with [`crate::MachineHandle::update`] before starting the machine.
    pub fn configure_member(&self, host: &mut HostConfig) {
        host.virtual_network = Some(self.name.clone());
        host.network_attachment_mode = self.mode.network_attachment_mode();
        host.subnet = self.subnet.clone();
        host.ipv6_prefix = self.ipv6_prefix;
        host.bridge_interface = None;
    }
}

pub(crate) struct VirtualNetworkStore<'a> {
    store: &'a Store,
    root: PathBuf,
    _lock: LifecycleLock,
}
impl<'a> VirtualNetworkStore<'a> {
    pub(crate) fn lock(store: &'a Store) -> Result<Self> {
        let root = store.networks_dir();
        fs::create_dir_all(&root)?;
        let lock = LifecycleLock::acquire(&root, true)?;
        Ok(Self {
            store,
            root,
            _lock: lock,
        })
    }
    fn path(&self, name: &str) -> Result<PathBuf> {
        resource_path(&self.root, name)
    }
    fn get(&self, name: &str) -> Result<VirtualNetwork> {
        let network: VirtualNetwork = read_resource(&self.root, name)?;
        network.validate()?;
        Ok(network)
    }

    fn resolve(&self, reference: &str) -> Result<VirtualNetwork> {
        if !crate::generated_id::is_full(reference) {
            match self.get(reference) {
                Ok(network) => return Ok(network),
                Err(error) if error.kind() == crate::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        crate::generated_id::resolve(
            self.list()?.into_iter().map(Ok),
            reference,
            "virtual network",
            |n| (&n.id, &n.name),
        )
    }

    fn list(&self) -> Result<Vec<VirtualNetwork>> {
        let mut networks = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                let network: VirtualNetwork = serde_json::from_slice(&fs::read(path)?)?;
                network.validate()?;
                networks.push(network);
            }
        }
        networks.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(networks)
    }
    fn occupied(&self) -> Result<Vec<Ipv4Subnet>> {
        let mut occupied: Vec<_> = self
            .list()?
            .into_iter()
            .map(|network| network.subnet)
            .collect();
        for id in self.store.ids()? {
            match self.store.load(&id) {
                Ok((record, _))
                    if record.host_config.network_attachment_mode
                        != NetworkAttachmentMode::Bridged =>
                {
                    occupied.push(record.host_config.subnet)
                }
                Ok(_) => {}
                Err(error) if error.kind() == crate::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(occupied)
    }
    fn create(
        &self,
        name: &str,
        mode: VirtualNetworkMode,
        subnet: Option<Ipv4Subnet>,
    ) -> Result<VirtualNetwork> {
        let path = self.path(name)?;
        if path.exists() {
            return Err(Error::conflict(format!(
                "virtual network already exists: {name}"
            )));
        }
        let occupied = self.occupied()?;
        let subnet = match subnet {
            Some(subnet) => {
                subnet.addresses()?;
                if occupied.iter().any(|other| overlaps(&subnet, other)) {
                    return Err(Error::conflict(
                        "virtual network subnet overlaps an existing network or machine",
                    ));
                }
                subnet
            }
            None => (64..=254)
                .filter(|third| !matches!(third, 105 | 128))
                .map(|third| Ipv4Subnet {
                    address: std::net::Ipv4Addr::new(192, 168, third, 0),
                    prefix_len: 24,
                })
                .find(|candidate| !occupied.iter().any(|other| overlaps(candidate, other)))
                .ok_or_else(|| Error::unavailable("no free automatic virtual network subnet"))?,
        };
        let id = crate::generated_id::generate()?;
        let ipv6_prefix = if mode == VirtualNetworkMode::Shared {
            let entropy = u64::from_str_radix(&id[..14], 16)
                .map_err(|_| Error::unavailable("invalid network identity entropy"))?;
            let prefix = std::net::Ipv6Addr::from(u128::from((0xfd_u64 << 56) | entropy) << 64);
            if self
                .list()?
                .iter()
                .any(|network| network.ipv6_prefix == Some(prefix))
            {
                return Err(Error::conflict(
                    "generated IPv6 prefix is already allocated; retry network creation",
                ));
            }
            Some(prefix)
        } else {
            None
        };
        let network = VirtualNetwork {
            id,
            name: name.into(),
            mode,
            subnet,
            ipv6_prefix,
            created: SystemTime::now(),
        };
        crate::store::write_atomic(&path, &serde_json::to_vec_pretty(&network)?)?;
        Ok(network)
    }
    pub(crate) fn assign(&self, host: &mut HostConfig) -> Result<()> {
        if host.network_attachment_mode == NetworkAttachmentMode::Bridged {
            if host.virtual_network.is_some() {
                return Err(Error::invalid_parameter(
                    "bridged attachment cannot join a virtual network",
                ));
            }
            return Ok(());
        }
        let network = if let Some(name) = &host.virtual_network {
            self.get(name)?
        } else {
            let mode = if host.network_attachment_mode == NetworkAttachmentMode::HostOnly {
                VirtualNetworkMode::HostOnly
            } else {
                VirtualNetworkMode::Shared
            };
            let name = format!(
                "{}-{}-{}",
                mode.as_str(),
                host.subnet.address,
                host.subnet.prefix_len
            );
            match self.get(&name) {
                Ok(network) => {
                    if network.mode != mode || network.subnet != host.subnet {
                        return Err(Error::conflict(
                            "implicit virtual network name conflicts with requested mode or subnet",
                        ));
                    }
                    network
                }
                Err(error) if error.kind() == crate::ErrorKind::NotFound => {
                    self.create(&name, mode, Some(host.subnet.clone()))?
                }
                Err(error) => return Err(error),
            }
        };
        network.configure_member(host);
        Ok(())
    }
}
fn resource_path(root: &Path, name: &str) -> Result<PathBuf> {
    if !crate::volumes::valid_name(name) || name.len() > 128 {
        return Err(Error::invalid_parameter("invalid virtual network name"));
    }
    Ok(root.join(format!("{name}.json")))
}
fn read_resource(root: &Path, name: &str) -> Result<VirtualNetwork> {
    match fs::read(resource_path(root, name)?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(Error::not_found(format!("no such virtual network: {name}")))
        }
        Err(error) => Err(error.into()),
    }
}

fn overlaps(a: &Ipv4Subnet, b: &Ipv4Subnet) -> bool {
    let prefix = a.prefix_len.min(b.prefix_len);
    let mask = u32::MAX << (32 - prefix);
    u32::from(a.address) & mask == u32::from(b.address) & mask
}
impl Engine {
    pub fn create_virtual_network(
        &self,
        name: &str,
        mode: VirtualNetworkMode,
        subnet: Option<Ipv4Subnet>,
    ) -> Result<VirtualNetwork> {
        VirtualNetworkStore::lock(&self.inner.store)?.create(name, mode, subnet)
    }
    pub fn virtual_networks(&self) -> Result<Vec<VirtualNetwork>> {
        VirtualNetworkStore::lock(&self.inner.store)?.list()
    }
    pub fn inspect_virtual_network(&self, reference: &str) -> Result<VirtualNetwork> {
        VirtualNetworkStore::lock(&self.inner.store)?.resolve(reference)
    }
    /// Removes an unused virtual network and returns its full ID.
    pub fn remove_virtual_network(&self, reference: &str) -> Result<String> {
        let networks = VirtualNetworkStore::lock(&self.inner.store)?;
        let network = networks.resolve(reference)?;
        let name = network.name.as_str();
        for id in self.inner.store.ids()? {
            let (record, _) = self.inner.store.load(&id)?;
            if record.host_config.virtual_network.as_deref() == Some(name) {
                return Err(Error::conflict(format!(
                    "virtual network is in use by {}",
                    record.name
                )));
            }
        }
        fs::remove_file(networks.path(name)?)?;
        Ok(network.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_subnets_skip_reserved_ranges() {
        for mode in [VirtualNetworkMode::Shared, VirtualNetworkMode::HostOnly] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path()).unwrap();
            let networks = VirtualNetworkStore::lock(&store).unwrap();
            for (name, subnet) in [
                ("before-default", "192.168.64.0/19"),
                ("before-default-2", "192.168.96.0/21"),
                ("before-default-3", "192.168.104.0/24"),
            ] {
                networks
                    .create(name, mode, Some(subnet.parse().unwrap()))
                    .unwrap();
            }
            assert_eq!(
                networks.create("after-default", mode, None).unwrap().subnet,
                "192.168.106.0/24".parse::<Ipv4Subnet>().unwrap()
            );
            for third in 107..128 {
                networks
                    .create(
                        &format!("occupied-{third}"),
                        mode,
                        Some(format!("192.168.{third}.0/24").parse().unwrap()),
                    )
                    .unwrap();
            }
            assert_eq!(
                networks
                    .create("after-reserved", mode, None)
                    .unwrap()
                    .subnet,
                "192.168.129.0/24".parse::<Ipv4Subnet>().unwrap()
            );
        }
    }

    #[test]
    fn default_membership_creates_the_documented_implicit_network() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        let mut host = HostConfig::default();
        networks.assign(&mut host).unwrap();
        assert_eq!(
            host.virtual_network.as_deref(),
            Some("shared-192.168.105.0-24")
        );
        assert_eq!(
            networks.get("shared-192.168.105.0-24").unwrap().subnet,
            "192.168.105.0/24".parse::<Ipv4Subnet>().unwrap()
        );
    }
}
