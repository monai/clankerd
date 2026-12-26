use clankerd_network_ipc::{NetworkAttachmentMode, Subnet, SubnetSpec};
use std::collections::BTreeMap;

use crate::subnets::{Family, choose};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub ipv4: Option<Subnet>,
    pub ipv6: Option<Subnet>,
}

#[derive(Clone, Debug)]
pub struct Attach {
    pub machine_id: String,
    pub network_id: String,
    pub mode: NetworkAttachmentMode,
    pub ipv4: Option<SubnetSpec>,
    pub ipv6: Option<SubnetSpec>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Start(u64, Network),
    WaitForStart(u64),
    WaitForRemoval(String),
}

enum Phase<S> {
    Starting,
    Connected { connection: u64, session: S },
    Removing,
    Unfinished,
}

struct Member<S> {
    machine_id: String,
    network_id: String,
    phase: Phase<S>,
}

/// Every interface that macOS may still hold is a member. A network, and
/// its claim on its subnets, lasts exactly as long as it has a member.
pub struct Registry<S> {
    networks: BTreeMap<String, Network>,
    members: BTreeMap<u64, Member<S>>,
    next: u64,
}
impl<S> Default for Registry<S> {
    fn default() -> Self {
        Self {
            networks: BTreeMap::new(),
            members: BTreeMap::new(),
            next: 0,
        }
    }
}

pub fn start_timeout_error(network_id: &str) -> String {
    format!("network {network_id} start timed out after 15 seconds")
}
pub fn removal_unfinished_error(network_id: &str) -> String {
    format!(
        "network {network_id} is still being removed; the previous vmnet removal has not finished; restart the network helper if it remains stuck"
    )
}

impl<S> Registry<S> {
    /// `awaited` is the start that the previous step waited for.
    pub fn attach(
        &mut self,
        request: &Attach,
        awaited: Option<u64>,
        local_subnets: impl FnOnce() -> Result<Vec<(Subnet, String)>, String>,
    ) -> Result<Step, String> {
        if let Some(start) = awaited.and_then(|id| self.members.get(&id))
            && matches!(start.phase, Phase::Unfinished)
        {
            return Err(start_timeout_error(&start.network_id));
        }
        let own = self
            .members
            .iter_mut()
            .find(|(_, m)| m.machine_id == request.machine_id);
        if let Some((id, member)) = own {
            return match member.phase {
                Phase::Starting => Ok(Step::WaitForStart(*id)),
                Phase::Connected { .. } | Phase::Removing => {
                    member.phase = Phase::Removing;
                    Ok(Step::WaitForRemoval(member.network_id.clone()))
                }
                Phase::Unfinished => Err(removal_unfinished_error(&member.network_id)),
            };
        }
        let network = match self.networks.get(&request.network_id) {
            Some(network) => {
                let peers = || {
                    self.members
                        .iter()
                        .filter(|(_, m)| m.network_id == request.network_id)
                };
                if let Some((id, _)) = peers().find(|(_, m)| matches!(m.phase, Phase::Starting)) {
                    return Ok(Step::WaitForStart(*id));
                }
                if !peers().any(|(_, m)| matches!(m.phase, Phase::Connected { .. })) {
                    if peers().any(|(_, m)| matches!(m.phase, Phase::Unfinished)) {
                        return Err(removal_unfinished_error(&request.network_id));
                    }
                    return Ok(Step::WaitForRemoval(request.network_id.clone()));
                }
                network.clone()
            }
            None => {
                // clankerd networks first: a running one also shows up as a
                // Mac interface, and the error must name the network.
                let mut in_use = Vec::new();
                for (id, network) in &self.networks {
                    for subnet in [network.ipv4, network.ipv6].into_iter().flatten() {
                        in_use.push((subnet, format!("clankerd network {id}")));
                    }
                }
                in_use.extend(local_subnets()?);
                let network = Network {
                    ipv4: choose(&in_use, Family::Ipv4, request.mode, request.ipv4)?,
                    ipv6: choose(&in_use, Family::Ipv6, request.mode, request.ipv6)?,
                };
                self.networks
                    .insert(request.network_id.clone(), network.clone());
                network
            }
        };
        let id = self.next;
        self.next += 1;
        self.members.insert(
            id,
            Member {
                machine_id: request.machine_id.clone(),
                network_id: request.network_id.clone(),
                phase: Phase::Starting,
            },
        );
        Ok(Step::Start(id, network))
    }

    pub fn connected(&mut self, id: u64, connection: u64, session: S) {
        self.members.get_mut(&id).unwrap().phase = Phase::Connected {
            connection,
            session,
        };
    }

    pub fn removing(&mut self, id: u64) {
        self.members.get_mut(&id).unwrap().phase = Phase::Removing;
    }

    /// Returns false when macOS has already finished the removal.
    pub fn unfinished(&mut self, id: u64) -> bool {
        let Some(member) = self.members.get_mut(&id) else {
            return false;
        };
        member.phase = Phase::Unfinished;
        true
    }

    pub fn removed(&mut self, id: u64) {
        let network_id = self.members.remove(&id).unwrap().network_id;
        if !self.members.values().any(|m| m.network_id == network_id) {
            self.networks.remove(&network_id);
        }
    }

    pub fn disconnect(&mut self, connection: u64) {
        if let Some(member) = self
            .members
            .values_mut()
            .find(|m| matches!(m.phase, Phase::Connected { connection: c, .. } if c == connection))
        {
            member.phase = Phase::Removing;
        }
    }

    pub fn session(&self, machine_id: &str) -> Option<&S> {
        self.members
            .values()
            .filter(|m| m.machine_id == machine_id)
            .find_map(|m| match &m.phase {
                Phase::Connected { session, .. } => Some(session),
                _ => None,
            })
    }

    pub fn sessions(&self) -> impl Iterator<Item = (u64, &S)> {
        self.members.values().filter_map(|m| match &m.phase {
            Phase::Connected {
                connection,
                session,
            } => Some((*connection, session)),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(machine_id: &str, network_id: &str) -> Attach {
        Attach {
            machine_id: machine_id.into(),
            network_id: network_id.into(),
            mode: NetworkAttachmentMode::Shared,
            ipv4: None,
            ipv6: None,
        }
    }
    fn step(registry: &mut Registry<()>, request: &Attach) -> Result<Step, String> {
        registry.attach(request, None, || Ok(Vec::new()))
    }
    fn start(registry: &mut Registry<()>, request: &Attach) -> (u64, Network) {
        match step(registry, request) {
            Ok(Step::Start(id, network)) => (id, network),
            other => panic!("expected a start, got {other:?}"),
        }
    }
    fn connect(registry: &mut Registry<()>, machine_id: &str, network_id: &str) -> (u64, Network) {
        let (id, network) = start(registry, &request(machine_id, network_id));
        registry.connected(id, id, ());
        (id, network)
    }

    #[test]
    fn a_network_keeps_its_subnets_until_its_last_interface_is_gone() {
        let mut registry = Registry::default();
        let (a, network) = connect(&mut registry, "a", "n");
        let (b, joined) = connect(&mut registry, "b", "n");
        assert_eq!(joined, network);
        registry.disconnect(a);
        registry.disconnect(b);
        registry.removed(a);
        assert_eq!(
            step(&mut registry, &request("c", "n")),
            Ok(Step::WaitForRemoval("n".into()))
        );
        assert_ne!(
            start(&mut registry, &request("d", "other")).1.ipv4,
            network.ipv4
        );
        registry.removed(b);
        assert_eq!(
            start(&mut registry, &request("c", "n")).1.ipv4,
            network.ipv4
        );
    }

    #[test]
    fn networks_that_start_together_get_different_subnets() {
        let mut registry = Registry::default();
        let (first_id, first) = start(&mut registry, &request("a", "first"));
        let (_, second) = start(&mut registry, &request("b", "second"));
        assert_ne!(first.ipv4, second.ipv4);
        assert_ne!(first.ipv6, second.ipv6);
        let mut third = request("c", "third");
        third.ipv4 = first.ipv4.map(|subnet| SubnetSpec {
            subnet,
            chosen: true,
        });
        assert_eq!(
            step(&mut registry, &third).unwrap_err(),
            "subnet 192.168.65.0/24 is already in use by clankerd network first"
        );
        registry.removed(first_id);
        assert_eq!(start(&mut registry, &third).1.ipv4, first.ipv4);
    }

    #[test]
    fn a_timed_out_start_fails_its_waiters_and_holds_its_subnets_until_removed() {
        let mut registry = Registry::default();
        let (id, network) = start(&mut registry, &request("a", "n"));
        let waiter = request("b", "n");
        assert_eq!(step(&mut registry, &waiter), Ok(Step::WaitForStart(id)));
        assert!(registry.unfinished(id));
        assert_eq!(
            registry.attach(&waiter, Some(id), || Ok(Vec::new())),
            Err(start_timeout_error("n"))
        );
        assert_eq!(
            step(&mut registry, &waiter),
            Err(removal_unfinished_error("n"))
        );
        let (_, other) = start(&mut registry, &request("c", "other"));
        assert_ne!(other.ipv4, network.ipv4);
        registry.removed(id);
        start(&mut registry, &waiter);
    }

    #[test]
    fn an_unfinished_removal_blocks_the_network_only_after_its_last_machine() {
        let mut registry = Registry::default();
        let (a, _) = connect(&mut registry, "a", "n");
        let (b, _) = connect(&mut registry, "b", "n");
        registry.disconnect(a);
        assert!(registry.unfinished(a));
        let (c, _) = connect(&mut registry, "c", "n");
        for id in [b, c] {
            registry.disconnect(id);
            registry.removed(id);
        }
        assert_eq!(
            step(&mut registry, &request("d", "n")),
            Err(removal_unfinished_error("n"))
        );
        registry.removed(a);
        assert!(!registry.unfinished(a));
        start(&mut registry, &request("d", "n"));
    }

    #[test]
    fn a_machine_has_one_interface_at_a_time() {
        let mut registry = Registry::default();
        let (id, _) = start(&mut registry, &request("a", "first"));
        let again = request("a", "second");
        assert_eq!(step(&mut registry, &again), Ok(Step::WaitForStart(id)));
        registry.connected(id, 1, ());
        assert_eq!(
            step(&mut registry, &again),
            Ok(Step::WaitForRemoval("first".into()))
        );
        assert!(registry.session("a").is_none());
        registry.removed(id);
        start(&mut registry, &again);
    }
}
