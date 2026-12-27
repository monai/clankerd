use clankerd_network_ipc::{NetworkAttachmentMode, Subnet, SubnetSpec};
use std::{
    io::Read,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Ipv4,
    Ipv6,
}

fn overlaps(a: Subnet, b: Subnet) -> bool {
    if a.is_ipv4() != b.is_ipv4() || a.is_link_local() || b.is_link_local() {
        return false;
    }
    if a.is_ipv4() {
        let (IpAddr::V4(address_a), IpAddr::V4(address_b)) = (a.address, b.address) else {
            return false;
        };
        let prefix = a.prefix_len.min(b.prefix_len);
        let mask = u32::MAX << (32 - prefix);
        u32::from(address_a) & mask == u32::from(address_b) & mask
    } else {
        let (IpAddr::V6(address_a), IpAddr::V6(address_b)) = (a.address, b.address) else {
            return false;
        };
        let prefix = a.prefix_len.min(b.prefix_len);
        let mask = u128::MAX << (128 - prefix);
        u128::from(address_a) & mask == u128::from(address_b) & mask
    }
}

/// The first in-use entry overlapping `subnet`, if any, as the error a
/// taken chosen subnet reports: the requested subnet, and what uses it
/// (a clankerd network, or a Mac interface, which is not one).
fn in_use_error(requested: Subnet, in_use: &[(Subnet, String)]) -> Option<String> {
    in_use
        .iter()
        .find(|(other, _)| overlaps(requested, *other))
        .map(|(other, owner)| {
            if *other == requested {
                format!(
                    "subnet {}/{} is already in use by {owner}",
                    requested.address, requested.prefix_len
                )
            } else {
                format!(
                    "subnet {}/{} overlaps {}/{} already in use by {owner}",
                    requested.address, requested.prefix_len, other.address, other.prefix_len
                )
            }
        })
}

fn is_free(candidate: Subnet, in_use: &[(Subnet, String)]) -> bool {
    !in_use.iter().any(|(other, _)| overlaps(candidate, *other))
}

fn pick_automatic_ipv4(in_use: &[(Subnet, String)]) -> Result<Subnet, String> {
    pick_automatic_ipv4_in_range(
        clankerd_network_ipc::channel::AUTOMATIC_IPV4_FIRST,
        clankerd_network_ipc::channel::AUTOMATIC_IPV4_LAST,
        in_use,
    )
}

fn pick_automatic_ipv4_in_range(
    first: u8,
    last: u8,
    in_use: &[(Subnet, String)],
) -> Result<Subnet, String> {
    (first..=last)
        .map(|third| Subnet {
            address: IpAddr::V4(Ipv4Addr::new(192, 168, third, 0)),
            prefix_len: 24,
        })
        .find(|candidate| is_free(*candidate, in_use))
        .ok_or_else(|| "no free automatic IPv4 subnet".to_owned())
}

fn pick_automatic_ipv6(in_use: &[(Subnet, String)]) -> Result<Subnet, String> {
    for _ in 0..100 {
        let mut bytes = [0u8; 8];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| e.to_string())?;
        let random = u64::from_le_bytes(bytes) & 0x00ff_ffff_ffff_ffff;
        let candidate = Subnet {
            address: IpAddr::V6(Ipv6Addr::from(u128::from((0xfd_u64 << 56) | random) << 64)),
            prefix_len: 64,
        };
        if is_free(candidate, in_use) {
            return Ok(candidate);
        }
    }
    Err("no free automatic IPv6 subnet".into())
}

fn pick_automatic(family: Family, in_use: &[(Subnet, String)]) -> Result<Subnet, String> {
    match family {
        Family::Ipv4 => pick_automatic_ipv4(in_use),
        Family::Ipv6 => pick_automatic_ipv6(in_use),
    }
}

pub(crate) fn validate(family: Family, subnet: Subnet) -> Result<(), String> {
    match family {
        Family::Ipv4 if !subnet.is_ipv4() => Err("IPv4 subnet must be an IPv4 address".into()),
        Family::Ipv6 if !subnet.is_ipv6() => Err("IPv6 subnet must be an IPv6 address".into()),
        _ => subnet.validate(),
    }
}

pub fn check_reported_ipv6(
    requested: Option<Subnet>,
    reported: Option<Ipv6Addr>,
) -> Result<(), String> {
    let Some(requested) = requested else {
        return Ok(());
    };
    match reported {
        Some(reported) if requested.address == IpAddr::V6(reported) => Ok(()),
        Some(reported) => Err(format!(
            "macOS reported IPv6 subnet {reported}/{} instead of the requested {}/{}",
            requested.prefix_len, requested.address, requested.prefix_len
        )),
        None => Err(format!(
            "macOS did not report the requested IPv6 subnet {}/{}",
            requested.address, requested.prefix_len
        )),
    }
}

/// Resolve one family's subnet for a starting network.
///
/// `requested` is `None` when no subnet is known yet: a fresh automatic subnet is picked (IPv4 always; IPv6
/// on shared networks only — host-only IPv6 stays link-local only,
/// so `Ok(None)`). `Some` carries a subnet the library saved: with
/// `chosen` it is the developer's, and it fails the start when in
/// use; without it, it is an automatic subnet, reused when free and
/// replaced with a fresh one when taken.
pub fn choose(
    in_use: &[(Subnet, String)],
    family: Family,
    mode: NetworkAttachmentMode,
    requested: Option<SubnetSpec>,
) -> Result<Option<Subnet>, String> {
    if mode == NetworkAttachmentMode::Bridged {
        return Ok(None);
    }
    let Some(spec) = requested else {
        return match (family, mode) {
            (Family::Ipv4, _) => pick_automatic_ipv4(in_use).map(Some),
            (Family::Ipv6, NetworkAttachmentMode::HostOnly) => Ok(None),
            (Family::Ipv6, _) => pick_automatic_ipv6(in_use).map(Some),
        };
    };
    validate(family, spec.subnet)?;
    if family == Family::Ipv6 && mode == NetworkAttachmentMode::HostOnly && spec.chosen {
        return Err(
            "chosen IPv6 subnet on a host-only network is not supported yet; create the network without --subnet"
                .into(),
        );
    }
    if spec.chosen {
        return match in_use_error(spec.subnet, in_use) {
            Some(error) => Err(error),
            None => Ok(Some(spec.subnet)),
        };
    }
    if is_free(spec.subnet, in_use) {
        return Ok(Some(spec.subnet));
    }
    pick_automatic(family, in_use).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(text: &str) -> Subnet {
        let (address, prefix_len) = text.split_once('/').unwrap();
        Subnet {
            address: address.parse().unwrap(),
            prefix_len: prefix_len.parse().unwrap(),
        }
    }
    fn v6(text: &str) -> Subnet {
        let (address, prefix_len) = text.split_once('/').unwrap();
        Subnet {
            address: address.parse().unwrap(),
            prefix_len: prefix_len.parse().unwrap(),
        }
    }
    fn spec(subnet: Subnet, chosen: bool) -> SubnetSpec {
        SubnetSpec { subnet, chosen }
    }
    fn in_use(entries: Vec<(Subnet, &str)>) -> Vec<(Subnet, String)> {
        entries
            .into_iter()
            .map(|(s, owner)| (s, owner.to_owned()))
            .collect()
    }
    fn clankerd(id: &str) -> String {
        format!("clankerd network {id}")
    }
    fn interface(name: &str) -> String {
        format!("Mac network interface {name} (not a clankerd network)")
    }

    #[test]
    fn free_saved_subnets_are_reused_in_each_family() {
        let in_use = in_use(vec![
            (v4("192.168.106.0/24"), "owner"),
            (v6("fd42:2::/64"), "owner"),
        ]);
        assert_eq!(
            choose(
                &in_use,
                Family::Ipv4,
                NetworkAttachmentMode::Shared,
                Some(spec(v4("192.168.105.0/24"), false)),
            )
            .unwrap(),
            Some(v4("192.168.105.0/24"))
        );
        assert_eq!(
            choose(
                &in_use,
                Family::Ipv6,
                NetworkAttachmentMode::Shared,
                Some(spec(v6("fd42:1::/64"), false)),
            )
            .unwrap(),
            Some(v6("fd42:1::/64"))
        );
    }

    #[test]
    fn taken_automatic_subnets_get_a_fresh_one_in_each_family() {
        let in_use = in_use(vec![
            (v4("192.168.105.0/24"), "owner"),
            (v6("fd42:1::/64"), "owner"),
        ]);
        assert_eq!(
            choose(
                &in_use,
                Family::Ipv4,
                NetworkAttachmentMode::Shared,
                Some(spec(v4("192.168.105.0/24"), false)),
            )
            .unwrap(),
            Some(v4(&format!(
                "192.168.{}.0/24",
                clankerd_network_ipc::channel::AUTOMATIC_IPV4_FIRST
            )))
        );
        let picked = choose(
            &in_use,
            Family::Ipv6,
            NetworkAttachmentMode::Shared,
            Some(spec(v6("fd42:1::/64"), false)),
        )
        .unwrap();
        assert!(picked.is_some_and(|subnet| {
            subnet.is_ipv6()
                && subnet.prefix_len == 64
                && subnet.address != v6("fd42:1::/64").address
                && matches!(subnet.address, IpAddr::V6(a)
                    if a.octets()[0] == 0xfd && u128::from(a) & u128::from(u64::MAX) == 0)
        }));
    }

    #[test]
    fn taken_chosen_subnets_fail_naming_the_subnet_and_what_uses_it_in_each_family() {
        let by_clankerd = in_use(vec![
            (v4("192.168.105.0/24"), &clankerd("team")),
            (v6("fd42:1::/64"), &clankerd("team")),
        ]);
        let error = choose(
            &by_clankerd,
            Family::Ipv4,
            NetworkAttachmentMode::Shared,
            Some(spec(v4("192.168.105.0/24"), true)),
        )
        .unwrap_err();
        assert!(error.contains("192.168.105.0/24"), "{error}");
        assert!(error.contains("clankerd network team"), "{error}");
        let error = choose(
            &by_clankerd,
            Family::Ipv6,
            NetworkAttachmentMode::Shared,
            Some(spec(v6("fd42:1::/64"), true)),
        )
        .unwrap_err();
        assert!(error.contains("fd42:1::/64"), "{error}");
        assert!(error.contains("clankerd network team"), "{error}");

        let by_interface = in_use(vec![
            (v4("192.168.105.0/24"), &interface("en0")),
            (v6("fd42:1::/64"), &interface("en0")),
        ]);
        let error = choose(
            &by_interface,
            Family::Ipv4,
            NetworkAttachmentMode::Shared,
            Some(spec(v4("192.168.105.0/24"), true)),
        )
        .unwrap_err();
        assert!(error.contains("192.168.105.0/24"), "{error}");
        assert!(error.contains("Mac network interface en0"), "{error}");
        assert!(error.contains("not a clankerd network"), "{error}");
        let error = choose(
            &by_interface,
            Family::Ipv6,
            NetworkAttachmentMode::Shared,
            Some(spec(v6("fd42:1::/64"), true)),
        )
        .unwrap_err();
        assert!(error.contains("fd42:1::/64"), "{error}");
        assert!(error.contains("Mac network interface en0"), "{error}");
        assert!(error.contains("not a clankerd network"), "{error}");

        assert_eq!(
            choose(
                &[],
                Family::Ipv4,
                NetworkAttachmentMode::Shared,
                Some(spec(v4("192.168.105.0/24"), true)),
            )
            .unwrap(),
            Some(v4("192.168.105.0/24"))
        );
        assert_eq!(
            choose(
                &[],
                Family::Ipv6,
                NetworkAttachmentMode::Shared,
                Some(spec(v6("fd42:1::/64"), true)),
            )
            .unwrap(),
            Some(v6("fd42:1::/64"))
        );
    }

    #[test]
    fn automatic_ipv4_pools_are_disjoint_per_channel() {
        for (first, last, expected_first) in [
            (65u8, 127u8, "192.168.65.0/24"),
            (160u8, 223u8, "192.168.160.0/24"),
        ] {
            // First free subnet is the pool's first, and the other channel's
            // pool never blocks it.
            let other_first = if first == 65 { 160 } else { 65 };
            let used = in_use(vec![(v4(&format!("192.168.{other_first}.0/24")), "owner")]);
            assert_eq!(
                pick_automatic_ipv4_in_range(first, last, &used).unwrap(),
                v4(expected_first)
            );
            // Taking the first advances by one, still inside the pool.
            let used = in_use(vec![(v4(expected_first), "owner")]);
            assert_eq!(
                pick_automatic_ipv4_in_range(first, last, &used).unwrap(),
                v4(&format!("192.168.{}.0/24", first + 1))
            );
            // A full pool has no pick outside it.
            let used: Vec<(Subnet, String)> = (first..=last)
                .map(|third| (v4(&format!("192.168.{third}.0/24")), "owner".to_owned()))
                .collect();
            assert!(pick_automatic_ipv4_in_range(first, last, &used).is_err());
        }
        // The compiled channel's pool matches its channel.
        let (first, last) = (
            clankerd_network_ipc::channel::AUTOMATIC_IPV4_FIRST,
            clankerd_network_ipc::channel::AUTOMATIC_IPV4_LAST,
        );
        assert_eq!(
            pick_automatic_ipv4(&[]).unwrap(),
            v4(&format!("192.168.{first}.0/24"))
        );
        assert!((65..=127).contains(&first) == clankerd_network_ipc::channel::IS_STABLE);
        assert!((160..=223).contains(&first) == !clankerd_network_ipc::channel::IS_STABLE);
        assert_eq!(last - first, if first == 65 { 62 } else { 63 });
    }

    #[test]
    fn unknown_families_are_picked_and_host_only_ipv6_stays_link_local() {
        assert_eq!(
            choose(&[], Family::Ipv4, NetworkAttachmentMode::Shared, None,).unwrap(),
            Some(v4(&format!(
                "192.168.{}.0/24",
                clankerd_network_ipc::channel::AUTOMATIC_IPV4_FIRST
            )))
        );
        assert!(
            choose(&[], Family::Ipv6, NetworkAttachmentMode::Shared, None,)
                .unwrap()
                .is_some_and(|subnet| matches!(subnet.address, IpAddr::V6(a)
                if subnet.prefix_len == 64
                    && a.octets()[0] == 0xfd
                    && u128::from(a) & u128::from(u64::MAX) == 0))
        );
        assert_eq!(
            choose(&[], Family::Ipv6, NetworkAttachmentMode::HostOnly, None,).unwrap(),
            None
        );
        assert_eq!(
            choose(&[], Family::Ipv4, NetworkAttachmentMode::Bridged, None,).unwrap(),
            None
        );
    }

    #[test]
    fn host_only_chosen_ipv6_fails_at_start() {
        let error = choose(
            &[],
            Family::Ipv6,
            NetworkAttachmentMode::HostOnly,
            Some(spec(v6("fd42:1::/64"), true)),
        )
        .unwrap_err();
        assert!(error.contains("not supported yet"), "{error}");
        assert!(error.contains("--subnet"), "{error}");
        assert!(!error.contains("macOS"), "{error}");
    }

    #[test]
    fn validate_rejects_unaligned_non_private_and_wrong_family_subnets() {
        assert!(validate(Family::Ipv4, v4("192.168.105.0/24")).is_ok());
        assert!(validate(Family::Ipv4, v4("192.168.105.1/24")).is_err());
        assert!(validate(Family::Ipv4, v4("8.8.8.0/24")).is_err());
        assert!(validate(Family::Ipv4, v4("192.168.105.0/31")).is_err());
        assert!(validate(Family::Ipv4, v6("fd42:1::/64")).is_err());
        assert!(validate(Family::Ipv6, v6("fd42:1::/64")).is_ok());
        assert!(validate(Family::Ipv6, v6("fd42:1::1/64")).is_err());
        assert!(validate(Family::Ipv6, v6("fe80::/64")).is_err());
        assert!(validate(Family::Ipv6, v6("2001:db8::/64")).is_err());
        assert!(validate(Family::Ipv6, v6("fd42::/63")).is_err());
        assert!(validate(Family::Ipv6, v4("192.168.105.0/24")).is_err());
    }

    #[test]
    fn check_reported_ipv6_covers_the_four_cases() {
        let requested = v6("fd42:1::/64");
        let reported = |text: &str| Some(text.parse::<Ipv6Addr>().unwrap());
        assert_eq!(check_reported_ipv6(None, None), Ok(()));
        assert_eq!(check_reported_ipv6(None, reported("fd42:1::")), Ok(()));
        assert_eq!(check_reported_ipv6(None, reported("fd42:2::")), Ok(()));
        assert_eq!(
            check_reported_ipv6(Some(requested), reported("fd42:1::")),
            Ok(())
        );
        assert_eq!(
            check_reported_ipv6(Some(requested), None).unwrap_err(),
            "macOS did not report the requested IPv6 subnet fd42:1::/64"
        );
        assert_eq!(
            check_reported_ipv6(Some(requested), reported("fd42:2::")).unwrap_err(),
            "macOS reported IPv6 subnet fd42:2::/64 instead of the requested fd42:1::/64"
        );
    }

    #[test]
    fn link_local_and_cross_family_entries_never_block_a_subnet() {
        let in_use = in_use(vec![
            (v6("fe80::/64"), "owner"),
            (v6("fd42:1::/64"), "owner"),
        ]);
        assert_eq!(
            choose(
                &in_use,
                Family::Ipv4,
                NetworkAttachmentMode::Shared,
                Some(spec(v4("192.168.105.0/24"), true)),
            )
            .unwrap(),
            Some(v4("192.168.105.0/24"))
        );
    }
}
