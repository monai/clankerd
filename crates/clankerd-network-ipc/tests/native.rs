#![cfg(target_os = "macos")]
use clankerd_network_ipc::{Connection, NetworkAttachmentMode, Request, Subnet, SubnetSpec};
use std::{
    net::IpAddr,
    os::unix::net::UnixDatagram,
    time::{Duration, Instant},
};

fn attach(owner: &Connection, network_id: &str, machine_id: &str) -> clankerd_network_ipc::Reply {
    owner
        .request(&Request::Attach {
            network_id: network_id.into(),
            mode: NetworkAttachmentMode::HostOnly,
            bridge_interface: None,
            machine_id: machine_id.into(),
            has_ipv4: true,
            has_ipv6: false,
            ipv4: Some(SubnetSpec {
                subnet: Subnet {
                    address: IpAddr::V4("192.168.231.0".parse().unwrap()),
                    prefix_len: 24,
                },
                chosen: true,
            }),
            ipv6: None,
        })
        .unwrap()
}
fn assert_gateway_arp(socket: &UnixDatagram) {
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mac = [2, 0, 0, 0, 0, 2];
    let mut request = vec![0u8; 42];
    request[..6].fill(255);
    request[6..12].copy_from_slice(&mac);
    request[12..22].copy_from_slice(&[8, 6, 0, 1, 8, 0, 6, 4, 0, 1]);
    request[22..28].copy_from_slice(&mac);
    request[28..32].copy_from_slice(&[192, 168, 231, 2]);
    request[38..42].copy_from_slice(&[192, 168, 231, 1]);
    socket.send(&request).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut response = [0u8; 65536];
    loop {
        assert!(
            Instant::now() < deadline,
            "gateway did not answer ARP through the packet socket"
        );
        match socket.recv(&mut response) {
            Ok(size)
                if size >= 42
                    && response[12..14] == [8, 6]
                    && response[20..22] == [0, 2]
                    && response[28..32] == [192, 168, 231, 1]
                    && response[38..42] == [192, 168, 231, 2] =>
            {
                break;
            }
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => panic!("packet receive: {error}"),
        }
    }
}

fn connected(machine_id: &str) -> bool {
    Connection::connect()
        .unwrap()
        .request(&Request::Status {
            machine_id: machine_id.into(),
        })
        .unwrap()
        .response
        .connected
}
#[test]
#[ignore = "requires the installed macOS network LaunchDaemon"]
fn two_interfaces_share_daemon_and_disconnect_releases_only_its_interface() {
    let network_id = format!("clankerd-ipc-test-{}", std::process::id());
    let machine_a = format!("{network_id}-a");
    let machine_b = format!("{network_id}-b");
    let owner_a = Connection::connect().unwrap();
    let owner_b = Connection::connect().unwrap();
    let reply_a = attach(&owner_a, &network_id, &machine_a);
    let reply_b = attach(&owner_b, &network_id, &machine_b);
    assert_eq!(
        reply_a.response.ipv4,
        vec![Subnet {
            address: IpAddr::V4("192.168.231.0".parse().unwrap()),
            prefix_len: 24,
        }]
    );
    assert!(reply_a.response.connected && reply_b.response.connected);
    assert!(reply_b.packet.is_some());
    let packet_a = UnixDatagram::from(reply_a.packet.unwrap());
    assert_gateway_arp(&packet_a);
    assert!(!connected("no-such-machine"));
    drop(owner_a);
    let deadline = Instant::now() + Duration::from_secs(10);
    while connected(&machine_a) {
        assert!(
            Instant::now() < deadline,
            "disconnected owner retained interface"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(connected(&machine_b));
    let replacement_owner = Connection::connect().unwrap();
    let replacement = attach(&replacement_owner, &network_id, &machine_a);
    assert!(connected(&machine_a));
    assert!(connected(&machine_b));
    assert_gateway_arp(&UnixDatagram::from(replacement.packet.unwrap()));
    drop(replacement_owner);
    drop(owner_b);
    let deadline = Instant::now() + Duration::from_secs(10);
    while connected(&machine_a) || connected(&machine_b) {
        assert!(
            Instant::now() < deadline,
            "disconnected owners retained interfaces"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
