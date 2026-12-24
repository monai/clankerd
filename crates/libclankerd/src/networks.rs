//! Persistent virtual networks; one process-shared lock protects membership and allocation.
use crate::store::{LifecycleLock, Store};
use crate::{
    Engine, Error, HostConfig, Ipv4Subnet, NetworkAttachmentMode, NetworkSelection, Result,
};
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

    pub(crate) const fn network_attachment_mode(self) -> NetworkAttachmentMode {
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

    /// Record this resource as the machine's network, preserving unrelated
    /// host settings. The host config holds only this network's ID; its
    /// subnet and IPv6 prefix are read from the network record at start.
    /// Persist the result with [`crate::MachineHandle::update`] before
    /// starting the machine.
    pub fn configure_member(&self, host: &mut HostConfig) {
        host.network = NetworkSelection::Reference(self.id.clone());
        host.network_attachment_mode = self.mode.network_attachment_mode();
        host.bridge_interface = None;
    }
}

pub(crate) struct VirtualNetworkStore {
    root: PathBuf,
    _lock: LifecycleLock,
}
impl VirtualNetworkStore {
    pub(crate) fn lock(store: &Store) -> Result<Self> {
        let root = store.networks_dir();
        fs::create_dir_all(&root)?;
        let lock = LifecycleLock::acquire(&root, true)?;
        Ok(Self { root, _lock: lock })
    }
    /// Networks are stored by ID: one `<id>.json` file per network.
    fn path(&self, id: &str) -> Result<PathBuf> {
        resource_path(&self.root, id)
    }
    fn get_by_id(&self, id: &str) -> Result<VirtualNetwork> {
        let network: VirtualNetwork = read_resource(&self.root, id)?;
        network.validate()?;
        Ok(network)
    }

    /// Resolve a name, full ID, or unique ID prefix. A full ID reads its
    /// file directly; anything else scans the stored networks.
    pub(crate) fn resolve(&self, reference: &str) -> Result<VirtualNetwork> {
        if crate::generated_id::is_full(reference) {
            match self.get_by_id(reference) {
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

    /// The `default` network, creating it when missing. A developer-created
    /// `default` keeps its settings. The caller holds the store lock, so
    /// concurrent creators converge on one network.
    fn default_network(&self) -> Result<VirtualNetwork> {
        match self.resolve("default") {
            Ok(network) => Ok(network),
            Err(error) if error.kind() == crate::ErrorKind::NotFound => {
                self.create("default", VirtualNetworkMode::Shared, None)
            }
            Err(error) => Err(error),
        }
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
        // Machines hold only a network ID now, so the networks themselves
        // are the only holders of subnets.
        Ok(self
            .list()?
            .into_iter()
            .map(|network| network.subnet)
            .collect())
    }
    fn create(
        &self,
        name: &str,
        mode: VirtualNetworkMode,
        subnet: Option<Ipv4Subnet>,
    ) -> Result<VirtualNetwork> {
        if name == "none" {
            return Err(Error::invalid_parameter(
                "virtual network name \"none\" is reserved for a machine with no network",
            ));
        }
        if !crate::volumes::valid_name(name) || name.len() > 128 {
            return Err(Error::invalid_parameter("invalid virtual network name"));
        }
        if self.list()?.iter().any(|network| network.name == name) {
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
                        "virtual network subnet overlaps an existing network",
                    ));
                }
                subnet
            }
            // 192.168.64.0/24 is macOS's default for other tools; the
            // first automatic subnet is 192.168.65.0/24.
            None => (65..=254)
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
            id: id.clone(),
            name: name.into(),
            mode,
            subnet,
            ipv6_prefix,
            created: SystemTime::now(),
        };
        crate::store::write_atomic(&self.path(&id)?, &serde_json::to_vec_pretty(&network)?)?;
        Ok(network)
    }
    /// Resolve the host config's network choice, creating `default` when
    /// needed, and rewrite the choice to the resolved network's ID.
    /// Idempotent: a reference that is already an ID resolves to the same
    /// network, so a host config from inspection can be assigned again.
    /// The store lock must be held (see [`Self::lock`]).
    pub(crate) fn assign(&self, host: &mut HostConfig) -> Result<()> {
        if host.network_attachment_mode == NetworkAttachmentMode::Bridged {
            if matches!(host.network, NetworkSelection::Reference(_)) {
                return Err(Error::invalid_parameter(
                    "bridged attachment cannot join a virtual network",
                ));
            }
            return Ok(());
        }
        let network = match &host.network {
            NetworkSelection::Default => self.default_network()?,
            NetworkSelection::Reference(reference) if reference == "default" => {
                self.default_network()?
            }
            NetworkSelection::Reference(reference) => self.resolve(reference)?,
            NetworkSelection::None => return Ok(()),
        };
        network.configure_member(host);
        Ok(())
    }
}
fn resource_path(root: &Path, id: &str) -> Result<PathBuf> {
    // `none` names no network, so it never identifies one by ID either.
    if id == "none" || !crate::volumes::valid_name(id) || id.len() > 128 {
        return Err(Error::invalid_parameter("invalid virtual network id"));
    }
    Ok(root.join(format!("{id}.json")))
}
fn read_resource(root: &Path, id: &str) -> Result<VirtualNetwork> {
    match fs::read(resource_path(root, id)?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(Error::not_found(format!("no such virtual network: {id}")))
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
    pub fn remove_virtual_network(&self, reference: &str) -> Result<String> {
        let networks = VirtualNetworkStore::lock(&self.inner.store)?;
        let network = networks.resolve(reference)?;
        for id in self.inner.store.ids()? {
            let (record, _) = self.inner.store.load(&id)?;
            if record.host_config.network_id.as_deref() == Some(network.id.as_str()) {
                return Err(Error::conflict(format!(
                    "virtual network is in use by {}",
                    record.name
                )));
            }
        }
        fs::remove_file(networks.path(&network.id)?)?;
        Ok(network.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_subnets_start_at_65_and_skip_occupied_ranges() {
        for mode in [VirtualNetworkMode::Shared, VirtualNetworkMode::HostOnly] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path()).unwrap();
            let networks = VirtualNetworkStore::lock(&store).unwrap();
            // 192.168.64.0/24 is left for macOS; allocation starts at 65,
            // and 105 and 128 are ordinary candidates now.
            assert_eq!(
                networks.create("first", mode, None).unwrap().subnet,
                "192.168.65.0/24".parse::<Ipv4Subnet>().unwrap()
            );
            networks
                .create("block", mode, Some("192.168.66.0/23".parse().unwrap()))
                .unwrap();
            assert_eq!(
                networks.create("after-block", mode, None).unwrap().subnet,
                "192.168.68.0/24".parse::<Ipv4Subnet>().unwrap()
            );
        }
    }

    #[test]
    fn default_membership_creates_one_shared_default_stored_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        let mut host = HostConfig::default();
        networks.assign(&mut host).unwrap();
        let id = match &host.network {
            NetworkSelection::Reference(id) => id.clone(),
            other => panic!("expected a resolved network id, got {other:?}"),
        };
        let network = networks.resolve("default").unwrap();
        assert_eq!(network.id, id);
        assert_eq!(network.mode, VirtualNetworkMode::Shared);
        assert!(network.ipv6_prefix.is_some());
        assert_eq!(network.subnet.prefix_len, 24);
        assert_eq!(&network.subnet.address.octets()[..2], &[192, 168]);
        assert!((65..=254).contains(&(network.subnet.address.octets()[2] as u16)));
        assert!(networks.path(&id).unwrap().exists());
        assert!(!networks.path("default").unwrap().exists());
        // Assigning again, by ID or by the name, converges on the same one.
        networks.assign(&mut host).unwrap();
        assert_eq!(host.network, NetworkSelection::Reference(id.clone()));
        let mut explicit = HostConfig {
            network: NetworkSelection::Reference("default".into()),
            ..Default::default()
        };
        networks.assign(&mut explicit).unwrap();
        assert_eq!(explicit.network, NetworkSelection::Reference(id));
        assert_eq!(networks.list().unwrap().len(), 1);
    }

    #[test]
    fn the_name_none_is_reserved() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        let error = networks
            .create("none", VirtualNetworkMode::Shared, None)
            .unwrap_err();
        assert_eq!(error.kind(), crate::ErrorKind::InvalidParameter);
        assert!(error.message().contains("none"), "{error}");
        assert!(error.message().contains("reserved"), "{error}");
        assert!(networks.list().unwrap().is_empty());
    }

    #[test]
    fn missing_non_default_reference_fails_and_duplicate_names_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        let mut host = HostConfig {
            network: NetworkSelection::Reference("missing".into()),
            ..Default::default()
        };
        assert_eq!(
            networks.assign(&mut host).unwrap_err().kind(),
            crate::ErrorKind::NotFound
        );
        networks
            .create("team", VirtualNetworkMode::Shared, None)
            .unwrap();
        assert_eq!(
            networks
                .create("team", VirtualNetworkMode::HostOnly, None)
                .unwrap_err()
                .kind(),
            crate::ErrorKind::Conflict
        );
    }
}
