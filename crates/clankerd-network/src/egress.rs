//! Validate selected IPv4/IPv6 source bounds before a guest frame reaches vmnet.
use clankerd_network_ipc::{NetworkAttachmentMode, Subnet};
use std::net::Ipv6Addr;

const NEXT_HEADER_ICMPV6: u8 = 58;
const ICMPV6_MLD_LISTENER_REPORT: u8 = 131;
const ICMPV6_MLD_LISTENER_DONE: u8 = 132;
const ICMPV6_ROUTER_SOLICITATION: u8 = 133;
const ICMPV6_NEIGHBOR_SOLICITATION: u8 = 135;
const ICMPV6_MLD_LISTENER_REPORT_V2: u8 = 143;

pub struct Policy {
    bridged: bool,
    host_only: bool,
    has_ipv4: bool,
    has_ipv6: bool,
    ipv4: Option<(u32, u32)>,
    prefix: Option<Ipv6Addr>,
}
impl Policy {
    pub fn new(
        mode: NetworkAttachmentMode,
        has_ipv4: bool,
        has_ipv6: bool,
        ipv4: Option<Subnet>,
        ipv6: Option<Subnet>,
    ) -> Result<Self, String> {
        let ipv4 = ipv4
            .map(|subnet| {
                let std::net::IpAddr::V4(address) = subnet.address else {
                    return Err("IPv4 subnet must be an IPv4 address".to_owned());
                };
                let bits = subnet.prefix_len;
                if !(8..=30).contains(&bits) {
                    return Err("expected aligned subnet /8 through /30".into());
                }
                let mask = u32::MAX << (32 - bits);
                let base = u32::from(address);
                if base & !mask != 0 {
                    return Err("expected aligned subnet /8 through /30".into());
                }
                Ok((base, mask))
            })
            .transpose()?;
        let prefix = ipv6
            .map(|subnet| {
                let std::net::IpAddr::V6(address) = subnet.address else {
                    return Err("IPv6 subnet must be an IPv6 address".to_owned());
                };
                if subnet.prefix_len != 64 {
                    return Err("expected IPv6 subnet /64".into());
                }
                Ok(address)
            })
            .transpose()?;
        Ok(Self {
            bridged: mode == NetworkAttachmentMode::Bridged,
            host_only: mode == NetworkAttachmentMode::HostOnly,
            has_ipv4,
            has_ipv6,
            ipv4,
            prefix,
        })
    }

    /// Unwrap 802.1Q / 802.1ad tags, returning the payload kind and offset.
    fn kind_and_offset(frame: &[u8]) -> Option<(u16, usize)> {
        let mut offset = 14;
        let kind = frame.get(12..14)?;
        let mut kind = u16::from_be_bytes([kind[0], kind[1]]);
        while matches!(kind, 0x8100 | 0x88a8) {
            let tag = frame.get(offset..offset + 4)?;
            kind = u16::from_be_bytes([tag[2], tag[3]]);
            offset += 4;
        }
        Some((kind, offset))
    }

    /// Guest-to-vmnet frames: the family must be present, and on
    /// shared/host-only networks the sender address must belong to
    /// the network (the Mac's own address is not a guest's).
    pub fn permits(&self, frame: &[u8]) -> bool {
        let Some((kind, offset)) = Self::kind_and_offset(frame) else {
            return false;
        };
        match kind {
            0x86dd => {
                if !self.has_ipv6 {
                    return false;
                }
                if self.bridged {
                    return true;
                }
                // Host-only networks have no routable IPv6 subnet,
                // but macOS may supply one unreported, so accept
                // link-local and fd00::/8 there.
                if self.host_only {
                    permits_ipv6(&frame[offset..], None, true)
                } else {
                    permits_ipv6(&frame[offset..], self.prefix, false)
                }
            }
            0x0806 => self.permits_arp(&frame[offset..]),
            0x0800 => self.permits_ipv4(&frame[offset..]),
            _ => true,
        }
    }

    /// vmnet-to-guest frames: only the family must be present. The
    /// sender check does not apply: the Mac's own gateway address
    /// and LAN addresses legitimately appear here.
    pub fn permits_inbound(&self, frame: &[u8]) -> bool {
        let Some((kind, _offset)) = Self::kind_and_offset(frame) else {
            return false;
        };
        match kind {
            0x86dd => self.has_ipv6,
            0x0806 | 0x0800 => self.has_ipv4,
            _ => true,
        }
    }

    fn permits_arp(&self, arp: &[u8]) -> bool {
        if !self.has_ipv4 || self.bridged {
            return self.has_ipv4;
        }
        let Some((base, mask)) = self.ipv4 else {
            return false;
        };
        // Ethernet/ARP: htype, ptype, hlen, plen, op, sender hardware
        // address, sender protocol address, target hardware address,
        // target protocol address.
        if arp.len() < 28
            || u16::from_be_bytes([arp[0], arp[1]]) != 1
            || u16::from_be_bytes([arp[2], arp[3]]) != 0x0800
            || arp[4] != 6
            || arp[5] != 4
            || !matches!(u16::from_be_bytes([arp[6], arp[7]]), 1 | 2)
        {
            return false;
        }
        let sender = u32::from_be_bytes(arp[14..18].try_into().unwrap());
        sender == 0 // an ARP probe for a first address
            || (sender & mask == base
                && sender != base
                && sender != base + 1
                && sender != (base | !mask))
    }

    fn permits_ipv4(&self, ip: &[u8]) -> bool {
        if !self.has_ipv4 || self.bridged {
            return self.has_ipv4;
        }
        let Some((base, mask)) = self.ipv4 else {
            return false;
        };
        if ip.len() < 20 || ip[0] >> 4 != 4 {
            return false;
        };
        let header = usize::from(ip[0] & 15) * 4;
        let length = usize::from(u16::from_be_bytes([ip[2], ip[3]]));
        if header < 20 || length < header || ip.len() < length {
            return false;
        }
        let source = u32::from_be_bytes(ip[12..16].try_into().unwrap());
        if source & mask == base && source != base && source != base + 1 && source != (base | !mask)
        {
            return true;
        }
        source == 0
            && ip[16..20] == [255; 4]
            && ip[9] == 17
            && u16::from_be_bytes([ip[6], ip[7]]) & 0x3fff == 0
            && length >= header + 8
            && ip[header..header + 4] == [0, 68, 0, 67]
    }
}

fn permits_ipv6(ip: &[u8], prefix: Option<Ipv6Addr>, accept_ula: bool) -> bool {
    if ip.len() < 40 || ip[0] >> 4 != 6 {
        return false;
    }
    let length = 40 + usize::from(u16::from_be_bytes([ip[4], ip[5]]));
    if ip.len() < length {
        return false;
    }
    let source = &ip[8..24];
    let link_local = |address: &[u8]| address[0] == 0xfe && address[1] & 0xc0 == 0x80;
    if prefix.is_some_and(|prefix| source[..8] == prefix.octets()[..8])
        || link_local(source)
        || (accept_ula && source[0] == 0xfd)
    {
        return true;
    }
    if source != [0; 16] || ip[24..26] != [0xff, 2] {
        return false;
    }
    let mut next = ip[6];
    let mut offset = 40;
    if next == 0 && length >= 48 {
        next = ip[40];
        offset += (usize::from(ip[41]) + 1) * 8;
    }
    if next != NEXT_HEADER_ICMPV6 || length < offset + 8 {
        return false;
    }
    match ip[offset] {
        ICMPV6_MLD_LISTENER_REPORT | ICMPV6_MLD_LISTENER_DONE | ICMPV6_MLD_LISTENER_REPORT_V2 => {
            true
        }
        ICMPV6_ROUTER_SOLICITATION => ip[7] == 255 && ip[26..39] == [0; 13] && ip[39] == 2,
        ICMPV6_NEIGHBOR_SOLICITATION if ip[7] == 255 && length >= offset + 24 => {
            let target = &ip[offset + 8..offset + 24];
            let solicited = [0xff, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xff];
            ip[24..37] == solicited
                && (prefix.is_some_and(|prefix| target[..8] == prefix.octets()[..8])
                    || link_local(target)
                    || (accept_ula && target[0] == 0xfd))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subnet(text: &str) -> Subnet {
        let (address, prefix_len) = text.split_once('/').unwrap();
        Subnet {
            address: address.parse().unwrap(),
            prefix_len: prefix_len.parse().unwrap(),
        }
    }
    fn policy() -> Policy {
        // IPv4-only shared network.
        Policy::new(
            NetworkAttachmentMode::Shared,
            true,
            false,
            Some(subnet("192.168.105.0/24")),
            None,
        )
        .unwrap()
    }
    fn with_ipv6(prefix: &str) -> Policy {
        Policy::new(
            NetworkAttachmentMode::Shared,
            true,
            true,
            Some(subnet("192.168.105.0/24")),
            Some(subnet(&format!("{prefix}/64"))),
        )
        .unwrap()
    }
    fn ipv6_only() -> Policy {
        Policy::new(
            NetworkAttachmentMode::Shared,
            false,
            true,
            None,
            Some(subnet("fd42:1::/64")),
        )
        .unwrap()
    }
    fn host_only() -> Policy {
        // Host-only with both families, no routable IPv6 subnet yet.
        Policy::new(
            NetworkAttachmentMode::HostOnly,
            true,
            true,
            Some(subnet("192.168.105.0/24")),
            None,
        )
        .unwrap()
    }

    fn packet(source: [u8; 4]) -> Vec<u8> {
        let mut frame = vec![0; 42];
        frame[12..14].copy_from_slice(&[8, 0]);
        frame[14] = 0x45;
        frame[16..18].copy_from_slice(&28u16.to_be_bytes());
        frame[23] = 17;
        frame[26..30].copy_from_slice(&source);
        frame[30..34].copy_from_slice(&[255; 4]);
        frame[34..38].copy_from_slice(&[0, 68, 0, 67]);
        frame
    }
    fn arp(sender: [u8; 4]) -> Vec<u8> {
        let mut frame = vec![0; 42];
        frame[12..14].copy_from_slice(&[8, 6]);
        frame[14..16].copy_from_slice(&1u16.to_be_bytes());
        frame[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
        frame[18] = 6;
        frame[19] = 4;
        frame[20..22].copy_from_slice(&1u16.to_be_bytes());
        frame[28..32].copy_from_slice(&sender);
        frame
    }

    #[test]
    fn selected_network_sources_and_aliases_pass_but_foreign_sources_do_not() {
        let host = policy();
        for source in [[192, 168, 105, 2], [192, 168, 105, 250]] {
            assert!(host.permits(&packet(source)));
        }
        for source in [
            [192, 168, 106, 2],
            [192, 168, 105, 1],
            [1, 1, 1, 1],
            [192, 168, 105, 0],
            [192, 168, 105, 255],
        ] {
            assert!(!host.permits(&packet(source)));
        }
    }

    #[test]
    fn source_zero_is_reserved_for_unfragmented_dhcp_broadcast() {
        let host = policy();
        let frame = packet([0; 4]);
        assert!(host.permits(&frame));
        for index in [20, 21, 23, 30, 34, 37] {
            let mut invalid = frame.clone();
            invalid[index] ^= 1;
            assert!(!host.permits(&invalid), "offset {index}");
        }
    }

    #[test]
    fn vlan_encapsulation_does_not_hide_a_foreign_source() {
        let host = policy();
        for source in [[192, 168, 105, 2], [192, 168, 106, 2]] {
            let mut frame = packet(source);
            let expected = host.permits(&frame);
            frame.splice(12..12, [0x88, 0xa8, 0, 7, 0x81, 0, 0, 8]);
            assert_eq!(host.permits(&frame), expected);
        }
    }

    #[test]
    fn truncated_ipv4_is_rejected_and_other_attachment_protocols_are_retained() {
        let host = policy();
        let frame = packet([192, 168, 105, 2]);
        for len in 14..frame.len() {
            assert!(!host.permits(&frame[..len]));
        }
        assert!(host.permits(&arp([192, 168, 105, 2])));
        let mut other = frame.clone();
        other[12..14].copy_from_slice(&0x88ccu16.to_be_bytes());
        assert!(host.permits(&other));
        assert!(!host.permits(b"VFKT"));
        let bridged = Policy::new(NetworkAttachmentMode::Bridged, true, true, None, None).unwrap();
        assert!(bridged.permits(&packet([203, 0, 113, 2])));
        assert!(bridged.permits(&ipv6_packet("2001:db8::2", "2001:db8::3", 17, &[0; 8])));
        let bridged_ipv4_only =
            Policy::new(NetworkAttachmentMode::Bridged, true, false, None, None).unwrap();
        assert!(bridged_ipv4_only.permits(&packet([203, 0, 113, 2])));
        assert!(!bridged_ipv4_only.permits(&ipv6_packet(
            "2001:db8::2",
            "2001:db8::3",
            17,
            &[0; 8]
        )));
    }
    fn ipv6_packet(source: &str, destination: &str, next: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0; 54];
        frame[12..14].copy_from_slice(&[0x86, 0xdd]);
        frame[14] = 0x60;
        frame[18..20].copy_from_slice(&(payload.len() as u16).to_be_bytes());
        frame[20] = next;
        frame[21] = 255;
        frame[22..38].copy_from_slice(&source.parse::<std::net::Ipv6Addr>().unwrap().octets());
        frame[38..54].copy_from_slice(&destination.parse::<std::net::Ipv6Addr>().unwrap().octets());
        frame.extend_from_slice(payload);
        frame
    }

    #[test]
    fn explicit_ipv6_prefix_rejects_foreign_sources_with_extensions_and_fragments() {
        let host = with_ipv6("fd42:1::");
        for next in [0, 17, 44, 58] {
            assert!(host.permits(&ipv6_packet("fd42:1::2", "fd42:2::2", next, &[0; 32])));
            assert!(!host.permits(&ipv6_packet("fd42:2::2", "fd42:3::2", next, &[0; 32])));
        }
        assert!(host.permits(&ipv6_packet("fe80::2", "ff02::fb", 17, &[0; 8])));
        assert!(!host.permits(&ipv6_packet("::", "fd42:2::2", 17, &[0; 8])));
    }

    #[test]
    fn ipv6_dad_router_solicitation_and_mld_bootstrap_survive_source_validation() {
        let host = with_ipv6("fd42:1::");
        let mut ns = vec![0; 24];
        ns[0] = 135;
        ns[8..24].copy_from_slice(&"fd42:1::2".parse::<std::net::Ipv6Addr>().unwrap().octets());
        assert!(host.permits(&ipv6_packet("::", "ff02::1:ff00:2", 58, &ns)));
        ns[8..24].copy_from_slice(&"fd42:2::2".parse::<std::net::Ipv6Addr>().unwrap().octets());
        assert!(!host.permits(&ipv6_packet("::", "ff02::1:ff00:2", 58, &ns)));
        assert!(host.permits(&ipv6_packet(
            "::",
            "ff02::2",
            58,
            &[133, 0, 0, 0, 0, 0, 0, 0]
        )));
        let mut mld = vec![0; 16];
        mld[0] = 58;
        mld[8] = 143;
        assert!(host.permits(&ipv6_packet("::", "ff02::16", 0, &mld)));
        assert!(!host.permits(&ipv6_packet("::", "ff02::fb", 17, &[0; 8])));
    }
    #[test]
    fn host_only_has_link_local_ipv6_without_foreign_global_sources() {
        let host = host_only();
        assert!(host.permits(&ipv6_packet("fe80::2", "ff02::fb", 17, &[0; 8])));
        // macOS may supply an unreported routable IPv6 subnet here.
        assert!(host.permits(&ipv6_packet("fd42:2::2", "fd42:3::2", 17, &[0; 8])));
        assert!(!host.permits(&ipv6_packet("2001:db8::2", "2001:db8::3", 17, &[0; 8])));
        let mut ns = vec![0; 24];
        ns[0] = 135;
        ns[8..24].copy_from_slice(&"fe80::2".parse::<std::net::Ipv6Addr>().unwrap().octets());
        assert!(host.permits(&ipv6_packet("::", "ff02::1:ff00:2", 58, &ns)));
    }

    #[test]
    fn a_network_without_ipv4_drops_ipv4_and_arp() {
        let host = ipv6_only();
        assert!(!host.permits(&packet([192, 168, 105, 2])));
        assert!(!host.permits(&arp([192, 168, 105, 2])));
        assert!(!host.permits(&arp([0; 4])));
        assert!(host.permits(&ipv6_packet("fd42:1::2", "fd42:1::3", 17, &[0; 8])));
    }

    #[test]
    fn an_ipv4_only_network_drops_ipv6() {
        let host = policy();
        assert!(!host.permits(&ipv6_packet("fd42:1::2", "fd42:1::3", 17, &[0; 8])));
        assert!(!host.permits(&ipv6_packet("fe80::2", "ff02::fb", 17, &[0; 8])));
        assert!(!host.permits_inbound(&ipv6_packet("fd42:1::2", "fd42:1::3", 17, &[0; 8])));
        assert!(host.permits_inbound(&packet([192, 168, 105, 1])));
    }

    #[test]
    fn arp_sender_protocol_address_is_checked_like_an_ipv4_source() {
        for host in [policy(), host_only()] {
            assert!(host.permits(&arp([192, 168, 105, 2])));
            assert!(host.permits(&arp([0; 4])));
            for sender in [
                [192, 168, 106, 2],
                [192, 168, 105, 1],
                [192, 168, 105, 0],
                [192, 168, 105, 255],
            ] {
                assert!(!host.permits(&arp(sender)), "sender {sender:?}");
            }
            let mut malformed = arp([192, 168, 105, 2]);
            malformed[18] = 5; // hlen
            assert!(!host.permits(&malformed));
            assert!(!host.permits(&arp([192, 168, 105, 2])[..20]));
        }
    }

    #[test]
    fn inbound_frames_need_only_the_family_not_a_guest_sender() {
        let host = policy();
        assert!(host.permits_inbound(&packet([192, 168, 105, 1])));
        assert!(host.permits_inbound(&packet([192, 168, 106, 2])));
        assert!(host.permits_inbound(&arp([192, 168, 106, 2])));
        assert!(!host.permits_inbound(b"VFKT"));
        let only6 = ipv6_only();
        assert!(only6.permits_inbound(&ipv6_packet("2001:db8::2", "2001:db8::3", 17, &[0; 8])));
        assert!(!only6.permits_inbound(&packet([192, 168, 105, 2])));
        assert!(!only6.permits_inbound(&arp([192, 168, 105, 2])));
    }
}
