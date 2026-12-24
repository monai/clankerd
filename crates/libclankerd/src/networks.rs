//! Persistent virtual networks; one process-shared lock protects membership and allocation.
use crate::store::{LifecycleLock, Store};
use crate::{Engine, Error, HostConfig, NetworkAttachmentMode, NetworkSelection, Result, Subnet};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VirtualNetworkMode {
    Shared,
    HostOnly,
    Bridged,
}
impl std::str::FromStr for VirtualNetworkMode {
    type Err = String;
    fn from_str(text: &str) -> std::result::Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == text)
            .ok_or_else(|| "virtual network mode must be shared, host-only or bridged".into())
    }
}
impl VirtualNetworkMode {
    pub const ALL: [Self; 3] = [Self::Shared, Self::HostOnly, Self::Bridged];

    pub const fn as_str(self) -> &'static str {
        self.network_attachment_mode().as_str()
    }

    pub(crate) const fn network_attachment_mode(self) -> NetworkAttachmentMode {
        match self {
            Self::Shared => NetworkAttachmentMode::Shared,
            Self::HostOnly => NetworkAttachmentMode::HostOnly,
            Self::Bridged => NetworkAttachmentMode::Bridged,
        }
    }
}

/// One IP family's part of a virtual network. `subnets` holds what the
/// network has: a subnet the developer chose, or subnets the helper
/// reported on a first start (IPv6 also lists its link-local subnet).
/// It is empty while no subnet is known yet, which is the normal state
/// for a bridged family and for host-only IPv6, which the helper
/// reports as link-local only. `chosen` records that a subnet was
/// chosen by the developer, so the helper fails it when it is in use
/// and picks a new one for an automatic subnet that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyPart {
    #[serde(default)]
    pub subnets: Vec<Subnet>,
    #[serde(default)]
    pub chosen: bool,
}
impl FamilyPart {
    /// The first routable subnet, skipping the link-local IPv6 subnet.
    pub fn routable_subnet(&self) -> Option<Subnet> {
        self.subnets
            .iter()
            .copied()
            .find(|subnet| !subnet.is_link_local())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualNetwork {
    pub id: String,
    pub name: String,
    pub mode: VirtualNetworkMode,
    /// The IPv4 part, or `None` when the network has no IPv4.
    pub ipv4: Option<FamilyPart>,
    /// The IPv6 part, or `None` when the network has no IPv6.
    pub ipv6: Option<FamilyPart>,
    /// Physical host interface; only set for bridged networks.
    pub bridge_interface: Option<String>,
    pub created: SystemTime,
}

impl VirtualNetwork {
    fn validate(&self) -> Result<()> {
        validate_bridge_interface(self.mode, &self.bridge_interface)?;
        if self.ipv4.is_none() && self.ipv6.is_none() {
            return Err(Error::invalid_parameter(
                "virtual network needs at least one IP family",
            ));
        }
        for (part, ipv4) in [(self.ipv4.as_ref(), true), (self.ipv6.as_ref(), false)] {
            let Some(part) = part else { continue };
            if part.chosen && part.subnets.is_empty() {
                return Err(Error::invalid_parameter("chosen IP family needs a subnet"));
            }
            for subnet in &part.subnets {
                if subnet.is_ipv4() != ipv4 {
                    return Err(Error::invalid_parameter(
                        "network subnet does not match its IP family",
                    ));
                }
                subnet.validate_saved()?;
            }
        }
        if self.mode == VirtualNetworkMode::Bridged
            && (self
                .ipv4
                .as_ref()
                .is_some_and(|part| !part.subnets.is_empty())
                || self
                    .ipv6
                    .as_ref()
                    .is_some_and(|part| !part.subnets.is_empty()))
        {
            return Err(Error::invalid_parameter(
                "bridged network has no subnet: the LAN supplies the addresses",
            ));
        }
        Ok(())
    }

    /// Record this resource as the machine's network, preserving unrelated
    /// host settings. The host config holds only this network's ID; its
    /// mode and subnets are read from the network record at start.
    /// Persist the result with [`crate::MachineHandle::update`] before
    /// starting the machine.
    pub fn configure_member(&self, host: &mut HostConfig) {
        host.network = NetworkSelection::Reference(self.id.clone());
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
            Err(error) if error.kind() == crate::ErrorKind::NotFound => self.create(
                "default",
                VirtualNetworkMode::Shared,
                false,
                false,
                Vec::new(),
                None,
            ),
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
    fn occupied_ipv4(&self) -> Result<Vec<Subnet>> {
        // Machines hold only a network ID now, so the networks themselves
        // are the only holders of subnets. Bridged networks hold none.
        Ok(self
            .list()?
            .into_iter()
            .filter_map(|network| network.ipv4)
            .flat_map(|part| part.subnets)
            .collect())
    }
    #[allow(clippy::too_many_arguments)]
    fn create(
        &self,
        name: &str,
        mode: VirtualNetworkMode,
        ipv4: bool,
        ipv6: bool,
        subnets: Vec<Subnet>,
        bridge_interface: Option<String>,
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
        validate_bridge_interface(mode, &bridge_interface)?;
        // A family is named by a switch or by a subnet; naming neither
        // gives both families.
        let has_ipv4 = ipv4 || subnets.iter().any(|subnet| subnet.is_ipv4());
        let has_ipv6 = ipv6 || subnets.iter().any(|subnet| subnet.is_ipv6());
        let (has_ipv4, has_ipv6) = if !has_ipv4 && !has_ipv6 {
            (true, true)
        } else {
            (has_ipv4, has_ipv6)
        };
        for subnet in &subnets {
            subnet.validate_chosen()?;
        }
        if subnets.iter().filter(|subnet| subnet.is_ipv4()).count() > 1 {
            return Err(Error::invalid_parameter("only one IPv4 subnet per network"));
        }
        if subnets.iter().filter(|subnet| subnet.is_ipv6()).count() > 1 {
            return Err(Error::invalid_parameter("only one IPv6 subnet per network"));
        }
        if mode == VirtualNetworkMode::Bridged && !subnets.is_empty() {
            return Err(Error::invalid_parameter(
                "bridged network has no subnet: the LAN supplies the addresses",
            ));
        }
        let id = crate::generated_id::generate()?;
        let chosen_ipv4 = subnets.iter().copied().find(|subnet| subnet.is_ipv4());
        let chosen_ipv6 = subnets.iter().copied().find(|subnet| subnet.is_ipv6());
        let ipv4 = if !has_ipv4 {
            None
        } else if let Some(subnet) = chosen_ipv4 {
            let occupied = self.occupied_ipv4()?;
            if occupied.iter().any(|other| overlaps(subnet, *other)) {
                return Err(Error::conflict(
                    "virtual network subnet overlaps an existing network",
                ));
            }
            Some(FamilyPart {
                subnets: vec![subnet],
                chosen: true,
            })
        } else if mode == VirtualNetworkMode::Bridged {
            Some(FamilyPart {
                subnets: Vec::new(),
                chosen: false,
            })
        } else {
            // 192.168.64.0/24 is macOS's default for other tools; the
            // first automatic subnet is 192.168.65.0/24. The helper
            // reuses a free automatic subnet and picks a new one when
            // it is taken on the Mac.
            let occupied = self.occupied_ipv4()?;
            let subnet = (65..=254)
                .map(|third| Subnet {
                    address: std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 168, third, 0)),
                    prefix_len: 24,
                })
                .find(|candidate| !occupied.iter().any(|other| overlaps(*candidate, *other)))
                .ok_or_else(|| Error::unavailable("no free automatic virtual network subnet"))?;
            Some(FamilyPart {
                subnets: vec![subnet],
                chosen: false,
            })
        };
        let ipv6 = if !has_ipv6 {
            None
        } else if let Some(subnet) = chosen_ipv6 {
            Some(FamilyPart {
                subnets: vec![subnet],
                chosen: true,
            })
        } else if mode == VirtualNetworkMode::Shared {
            // Shared IPv6 gets an automatic fd00::/8 /64 derived from
            // the network ID; host-only IPv6 stays link-local only
            // (the helper reports fe80::/64 on first start, and any
            // routable subnet macOS supplies unreported is accepted
            // by the packet relay, never chosen here).
            let entropy = u64::from_str_radix(&id[..14], 16)
                .map_err(|_| Error::unavailable("invalid network identity entropy"))?;
            let subnet = Subnet {
                address: std::net::IpAddr::V6(std::net::Ipv6Addr::from(
                    u128::from((0xfd_u64 << 56) | entropy) << 64,
                )),
                prefix_len: 64,
            };
            if self
                .list()?
                .iter()
                .filter_map(|network| network.ipv6.as_ref())
                .flat_map(|part| part.subnets.iter())
                .any(|other| other.address == subnet.address)
            {
                return Err(Error::conflict(
                    "generated IPv6 subnet is already allocated; retry network creation",
                ));
            }
            Some(FamilyPart {
                subnets: vec![subnet],
                chosen: false,
            })
        } else {
            Some(FamilyPart {
                subnets: Vec::new(),
                chosen: false,
            })
        };
        let network = VirtualNetwork {
            id: id.clone(),
            name: name.into(),
            mode,
            ipv4,
            ipv6,
            bridge_interface,
            created: SystemTime::now(),
        };
        network.validate()?;
        crate::store::write_atomic(&self.path(&id)?, &serde_json::to_vec_pretty(&network)?)?;
        Ok(network)
    }
    /// Persist subnets a helper attach reported, keeping the chosen
    /// flag and everything else. The link-local IPv6 subnet is kept
    /// when the helper reports it; callers never send it back.
    pub(crate) fn save_reported_subnets(
        &self,
        id: &str,
        ipv4: Vec<Subnet>,
        ipv6: Vec<Subnet>,
    ) -> Result<()> {
        let mut network = self.get_by_id(id)?;
        if !ipv4.is_empty() {
            for subnet in &ipv4 {
                subnet.validate_saved()?;
            }
            let part = network.ipv4.get_or_insert(FamilyPart {
                subnets: Vec::new(),
                chosen: false,
            });
            part.subnets = ipv4;
        }
        if !ipv6.is_empty() {
            for subnet in &ipv6 {
                subnet.validate_saved()?;
            }
            let part = network.ipv6.get_or_insert(FamilyPart {
                subnets: Vec::new(),
                chosen: false,
            });
            part.subnets = ipv6;
        }
        network.validate()?;
        crate::store::write_atomic(&self.path(id)?, &serde_json::to_vec_pretty(&network)?)?;
        Ok(())
    }
    /// Resolve the host config's network choice, creating `default` when
    /// needed, and rewrite the choice to the resolved network's ID.
    /// Idempotent: a reference that is already an ID resolves to the same
    /// network, so a host config from inspection can be assigned again.
    /// The store lock must be held (see [`Self::lock`]).
    pub(crate) fn assign(&self, host: &mut HostConfig) -> Result<()> {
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
/// A bridged network names one explicit physical interface; other modes
/// name none. The interface's availability is checked separately, at
/// machine start, against the helper's interface list.
fn validate_bridge_interface(
    mode: VirtualNetworkMode,
    bridge_interface: &Option<String>,
) -> Result<()> {
    match (mode, bridge_interface) {
        (VirtualNetworkMode::Bridged, Some(interface))
            if !interface.is_empty()
                && interface.len() < libc::IFNAMSIZ
                && interface
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) =>
        {
            Ok(())
        }
        (VirtualNetworkMode::Bridged, _) => Err(Error::invalid_parameter(
            "bridged networking requires an explicit physical bridge interface name",
        )),
        (_, Some(_)) => Err(Error::invalid_parameter(
            "bridge interface is only valid for bridged networking",
        )),
        (_, None) => Ok(()),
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

fn overlaps(a: Subnet, b: Subnet) -> bool {
    let (std::net::IpAddr::V4(address_a), std::net::IpAddr::V4(address_b)) = (a.address, b.address)
    else {
        return false;
    };
    let prefix = a.prefix_len.min(b.prefix_len);
    let mask = u32::MAX << (32 - prefix);
    u32::from(address_a) & mask == u32::from(address_b) & mask
}
impl Engine {
    pub fn create_virtual_network(
        &self,
        name: &str,
        mode: VirtualNetworkMode,
        ipv4: bool,
        ipv6: bool,
        subnets: Vec<Subnet>,
        bridge_interface: Option<String>,
    ) -> Result<VirtualNetwork> {
        VirtualNetworkStore::lock(&self.inner.store)?.create(
            name,
            mode,
            ipv4,
            ipv6,
            subnets,
            bridge_interface,
        )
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

    fn subnet(text: &str) -> Subnet {
        text.parse().unwrap()
    }

    #[test]
    fn automatic_ipv4_starts_at_65_and_skips_occupied_ranges() {
        for mode in [VirtualNetworkMode::Shared, VirtualNetworkMode::HostOnly] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path()).unwrap();
            let networks = VirtualNetworkStore::lock(&store).unwrap();
            let first = networks
                .create("first", mode, false, false, Vec::new(), None)
                .unwrap();
            assert_eq!(first.ipv4.unwrap().subnets, vec![subnet("192.168.65.0/24")]);
            networks
                .create(
                    "block",
                    mode,
                    false,
                    false,
                    vec![subnet("192.168.66.0/23")],
                    None,
                )
                .unwrap();
            assert_eq!(
                networks
                    .create("after-block", mode, false, false, Vec::new(), None)
                    .unwrap()
                    .ipv4
                    .unwrap()
                    .subnets,
                vec![subnet("192.168.68.0/24")]
            );
        }
    }

    #[test]
    fn family_switches_and_subnets_select_families_and_neither_gives_both() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        let ipv4_only = networks
            .create(
                "v4",
                VirtualNetworkMode::Shared,
                true,
                false,
                Vec::new(),
                None,
            )
            .unwrap();
        assert!(ipv4_only.ipv4.is_some());
        assert_eq!(ipv4_only.ipv6, None);
        let ipv6_only = networks
            .create(
                "v6",
                VirtualNetworkMode::Shared,
                false,
                true,
                Vec::new(),
                None,
            )
            .unwrap();
        assert_eq!(ipv6_only.ipv4, None);
        assert!(ipv6_only.ipv6.unwrap().subnets[0].is_ipv6());
        let subnet_only = networks
            .create(
                "sub",
                VirtualNetworkMode::HostOnly,
                false,
                false,
                vec![subnet("192.168.120.0/24")],
                None,
            )
            .unwrap();
        assert_eq!(
            subnet_only.ipv4.unwrap().subnets,
            vec![subnet("192.168.120.0/24")]
        );
        assert_eq!(subnet_only.ipv6, None);
        let both = networks
            .create(
                "both",
                VirtualNetworkMode::Shared,
                false,
                false,
                Vec::new(),
                None,
            )
            .unwrap();
        assert!(both.ipv4.is_some() && both.ipv6.is_some());
        // Two subnets in one family fail; one in each family is both.
        assert_eq!(
            networks
                .create(
                    "dup",
                    VirtualNetworkMode::Shared,
                    false,
                    false,
                    vec![subnet("192.168.121.0/24"), subnet("192.168.122.0/24")],
                    None,
                )
                .unwrap_err()
                .kind(),
            crate::ErrorKind::InvalidParameter
        );
        assert!(
            networks
                .create(
                    "mixed",
                    VirtualNetworkMode::Shared,
                    false,
                    false,
                    vec![subnet("192.168.121.0/24"), subnet("fd42:1::/64")],
                    None,
                )
                .is_ok()
        );
    }

    #[test]
    fn host_only_ipv6_is_link_local_only_until_the_helper_reports_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        let network = networks
            .create(
                "host",
                VirtualNetworkMode::HostOnly,
                false,
                false,
                Vec::new(),
                None,
            )
            .unwrap();
        let ipv6 = network.ipv6.unwrap();
        assert!(ipv6.subnets.is_empty() && !ipv6.chosen);
        let chosen = networks
            .create(
                "host-chosen",
                VirtualNetworkMode::HostOnly,
                false,
                false,
                vec![subnet("fd42:2::/64")],
                None,
            )
            .unwrap();
        assert_eq!(
            chosen.ipv6.as_ref().unwrap().subnets,
            vec![subnet("fd42:2::/64")]
        );
        assert!(chosen.ipv6.as_ref().unwrap().chosen);
        // A reported link-local subnet is saved, keeping chosen unset.
        // It is never chosen, so it is built directly rather than parsed.
        let link_local = Subnet {
            address: "fe80::".parse().unwrap(),
            prefix_len: 64,
        };
        networks
            .save_reported_subnets(&network.id, Vec::new(), vec![link_local])
            .unwrap();
        let saved = networks.resolve("host").unwrap();
        assert_eq!(saved.ipv6.unwrap().subnets, vec![link_local]);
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
        assert!(network.ipv6.is_some());
        let subnet = network
            .ipv4
            .expect("shared network has IPv4")
            .subnets
            .into_iter()
            .next()
            .expect("shared network has an IPv4 subnet");
        assert_eq!(subnet.prefix_len, 24);
        let std::net::IpAddr::V4(address) = subnet.address else {
            panic!("expected an IPv4 subnet, got {subnet:?}");
        };
        assert_eq!(&address.octets()[..2], &[192, 168]);
        assert!((65..=254).contains(&(address.octets()[2] as u16)));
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
            .create(
                "none",
                VirtualNetworkMode::Shared,
                false,
                false,
                Vec::new(),
                None,
            )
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
            .create(
                "team",
                VirtualNetworkMode::Shared,
                false,
                false,
                Vec::new(),
                None,
            )
            .unwrap();
        assert_eq!(
            networks
                .create(
                    "team",
                    VirtualNetworkMode::HostOnly,
                    false,
                    false,
                    Vec::new(),
                    None
                )
                .unwrap_err()
                .kind(),
            crate::ErrorKind::Conflict
        );
    }

    #[test]
    fn bridged_networks_take_their_interface_and_no_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let networks = VirtualNetworkStore::lock(&store).unwrap();
        for (subnets, bridge) in [
            (Vec::new(), None),
            (Vec::new(), Some("".to_owned())),
            (Vec::new(), Some("../en0".to_owned())),
            (vec![subnet("192.168.109.0/24")], Some("en0".to_owned())),
        ] {
            let error = networks
                .create(
                    "lan",
                    VirtualNetworkMode::Bridged,
                    false,
                    false,
                    subnets,
                    bridge,
                )
                .unwrap_err();
            assert_eq!(error.kind(), crate::ErrorKind::InvalidParameter);
            assert!(
                error.message().contains("interface") || error.message().contains("LAN"),
                "{error}"
            );
        }
        assert_eq!(
            networks
                .create(
                    "lan",
                    VirtualNetworkMode::Shared,
                    false,
                    false,
                    Vec::new(),
                    Some("en0".to_owned()),
                )
                .unwrap_err()
                .message(),
            "bridge interface is only valid for bridged networking"
        );
        let network = networks
            .create(
                "lan",
                VirtualNetworkMode::Bridged,
                false,
                false,
                Vec::new(),
                Some("en0".to_owned()),
            )
            .unwrap();
        assert_eq!(network.ipv4.as_ref().unwrap().subnets, Vec::new());
        assert_eq!(network.ipv6.as_ref().unwrap().subnets, Vec::new());
        assert_eq!(network.bridge_interface.as_deref(), Some("en0"));
        assert_eq!(networks.resolve("lan").unwrap(), network);
    }
}
