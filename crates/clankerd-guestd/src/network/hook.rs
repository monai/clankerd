//! Binary dhcpcd hook. No OCI shell, resolvconf, hostname or mDNS hooks.
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::net::{IpAddr, Ipv6Addr};
use std::os::fd::AsRawFd;
use std::path::Path;

use serde::{Deserialize, Serialize};

const STATE: &str = "/run/clankerd/network";

#[derive(Default, Serialize, Deserialize)]
struct Contribution {
    servers: Vec<TimedValue>,
    search: Vec<TimedValue>,
    evidence: bool,
}
#[derive(Serialize, Deserialize)]
struct TimedValue {
    value: String,
    expires: Option<u64>,
}

pub fn evidence(source: &str) -> bool {
    fs::read(Path::new(STATE).join(format!("{source}.json")))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Contribution>(&bytes).ok())
        .is_some_and(|data| data.evidence)
}

pub fn clear() -> io::Result<()> {
    let state = Path::new(STATE);
    let _lock = lock(state)?;
    for source in ["dhcp", "dhcp6", "ra"] {
        match fs::remove_file(state.join(format!("{source}.json"))) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    refresh_locked()
}

pub fn run() -> io::Result<()> {
    let env: HashMap<String, String> = std::env::vars().collect();
    let interface = env.get("interface").map(String::as_str).unwrap_or("");
    if interface != "eth0" {
        return Ok(());
    }
    let reason = env.get("reason").map(String::as_str).unwrap_or("");
    let state = Path::new(STATE);
    let _lock = lock(state)?;
    if matches!(
        reason,
        "NOCARRIER" | "NOCARRIER_ROAMING" | "STOPPED" | "DEPARTED"
    ) {
        for source in ["dhcp", "dhcp6", "ra"] {
            let _ = fs::remove_file(state.join(format!("{source}.json")));
        }
        return refresh_locked();
    }
    let source = match env.get("protocol").map(String::as_str) {
        Some("dhcp") => "dhcp",
        Some("dhcp6") => "dhcp6",
        Some("ra") => "ra",
        _ => return Ok(()),
    };
    let path = state.join(format!("{source}.json"));
    if matches!(
        reason,
        "EXPIRE" | "EXPIRE6" | "RELEASE" | "RELEASE6" | "NAK" | "STOP" | "STOP6"
    ) {
        let _ = fs::remove_file(path);
        return refresh_locked();
    }
    let mut data = Contribution::default();
    match source {
        "dhcp" => {
            data.evidence = matches!(reason, "BOUND" | "RENEW" | "REBIND" | "REBOOT" | "INFORM");
            add_servers(&mut data, &env, "new_domain_name_servers", interface, None);
            add_search(&mut data, &env, "new_domain_search", None);
            if data.search.is_empty() {
                add_search(&mut data, &env, "new_domain_name", None);
            }
        }
        "dhcp6" => {
            data.evidence = matches!(
                reason,
                "BOUND6" | "RENEW6" | "REBIND6" | "REBOOT6" | "INFORM6"
            );
            add_servers(&mut data, &env, "new_dhcp6_name_servers", interface, None);
            add_search(&mut data, &env, "new_dhcp6_domain_search", None);
        }
        _ => {
            data.evidence = env.contains_key("nd1_acquired");
            for i in 1..=128 {
                let Some(acquired) = number(&env, &format!("nd{i}_acquired")) else {
                    break;
                };
                let Some(now) = number(&env, &format!("nd{i}_now")) else {
                    continue;
                };
                for j in 1..=128 {
                    let rdnss = format!("nd{i}_rdnss{j}");
                    let dnssl = format!("nd{i}_dnssl{j}");
                    let rlife = number(&env, &format!("{rdnss}_lifetime"));
                    let dlife = number(&env, &format!("{dnssl}_lifetime"));
                    if rlife.is_none() && dlife.is_none() {
                        break;
                    }
                    if let Some(remaining) = rlife
                        .and_then(|life| life.checked_sub(now.saturating_sub(acquired)))
                        .filter(|&remaining| remaining > 0)
                    {
                        add_servers(
                            &mut data,
                            &env,
                            &format!("{rdnss}_servers"),
                            interface,
                            Some(monotonic_secs() + remaining),
                        );
                    }
                    if let Some(remaining) = dlife
                        .and_then(|life| life.checked_sub(now.saturating_sub(acquired)))
                        .filter(|&remaining| remaining > 0)
                    {
                        add_search(
                            &mut data,
                            &env,
                            &format!("{dnssl}_search"),
                            Some(monotonic_secs() + remaining),
                        );
                    }
                }
            }
        }
    }
    let temporary = state.join(format!("{source}.{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_vec(&data)?)?;
    fs::rename(temporary, path)?;
    refresh_locked()
}

fn number(env: &HashMap<String, String>, key: &str) -> Option<u64> {
    env.get(key)?.parse().ok()
}
fn add_servers(
    data: &mut Contribution,
    env: &HashMap<String, String>,
    key: &str,
    interface: &str,
    expires: Option<u64>,
) {
    if let Some(text) = env.get(key) {
        for server in text.split_whitespace() {
            let bare = server.split('%').next().unwrap_or("");
            if let Ok(address) = bare.parse::<IpAddr>() {
                let value = match address {
                    IpAddr::V6(v6) if link_local(v6) => format!("{v6}%{interface}"),
                    _ => address.to_string(),
                };
                data.servers.push(TimedValue { value, expires });
            }
        }
    }
}
fn add_search(
    data: &mut Contribution,
    env: &HashMap<String, String>,
    key: &str,
    expires: Option<u64>,
) {
    if let Some(text) = env.get(key) {
        for domain in text.split_whitespace().filter(|domain| {
            domain.len() <= 253
                && domain
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
        }) {
            data.search.push(TimedValue {
                value: domain.into(),
                expires,
            });
        }
    }
}
fn link_local(address: Ipv6Addr) -> bool {
    address.segments()[0] & 0xffc0 == 0xfe80
}
fn monotonic_secs() -> u64 {
    unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time);
        time.tv_sec.max(0) as u64
    }
}

pub fn refresh() -> io::Result<()> {
    let _lock = lock(Path::new(STATE))?;
    refresh_locked()
}

fn lock(state: &Path) -> io::Result<File> {
    fs::create_dir_all(state)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(state.join("resolver.lock"))?;
    loop {
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(file);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Orders DNS servers by family: IPv6 and IPv4 alternate, starting with
/// IPv6 (RFC 8305 section 3.1), and when one family runs out the rest of
/// the other follows. Among IPv6 servers, DHCPv6 entries come before
/// router-advertisement entries (RFC 8106 section 5.3.1). A server
/// learned twice is listed once, deduplicated by parsed address so a
/// `%zone` suffix does not make one server look like two; the first
/// spelling wins. Entries that do not parse as an address are kept,
/// deduplicated by spelling, after the interleaved addresses.
fn order_servers(dhcp: &[String], dhcp6: &[String], ra: &[String]) -> Vec<String> {
    let mut seen: HashSet<IpAddr> = HashSet::new();
    let mut unparsed: Vec<&str> = Vec::new();
    let ipv6 = family_servers(&[dhcp6, ra, dhcp], true, &mut seen, &mut unparsed);
    let ipv4 = family_servers(&[dhcp, dhcp6, ra], false, &mut seen, &mut unparsed);
    let mut ordered = Vec::with_capacity(ipv6.len() + ipv4.len() + unparsed.len());
    let mut ipv6 = ipv6.into_iter();
    let mut ipv4 = ipv4.into_iter();
    loop {
        match (ipv6.next(), ipv4.next()) {
            (Some(v6), Some(v4)) => {
                ordered.push(v6);
                ordered.push(v4);
            }
            (Some(v6), None) => {
                ordered.push(v6);
                ordered.extend(ipv6);
                break;
            }
            (None, Some(v4)) => {
                ordered.push(v4);
                ordered.extend(ipv4);
                break;
            }
            (None, None) => break,
        }
    }
    ordered.extend(unparsed.into_iter().map(str::to_string));
    ordered
}

fn family_servers<'a>(
    sources: &[&'a [String]],
    want_v6: bool,
    seen: &mut HashSet<IpAddr>,
    unparsed: &mut Vec<&'a str>,
) -> Vec<String> {
    let mut out = Vec::new();
    for source in sources {
        for server in *source {
            let Some(address) = server
                .split('%')
                .next()
                .and_then(|bare| bare.parse::<IpAddr>().ok())
            else {
                if !unparsed.contains(&server.as_str()) {
                    unparsed.push(server.as_str());
                }
                continue;
            };
            if address.is_ipv6() != want_v6 || !seen.insert(address) {
                continue;
            }
            out.push(server.clone());
        }
    }
    out
}

fn refresh_locked() -> io::Result<()> {
    let state = Path::new(STATE);
    let mut dhcp_servers = Vec::new();
    let mut dhcp6_servers = Vec::new();
    let mut ra_servers = Vec::new();
    let mut search = Vec::new();
    let now = monotonic_secs();
    for source in ["dhcp", "dhcp6", "ra"] {
        let path = state.join(format!("{source}.json"));
        let Some(data) = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Contribution>(&bytes).ok())
        else {
            continue;
        };
        let servers = match source {
            "dhcp" => &mut dhcp_servers,
            "dhcp6" => &mut dhcp6_servers,
            _ => &mut ra_servers,
        };
        for value in data.servers {
            if value.expires.is_none_or(|expires| expires > now) {
                servers.push(value.value);
            }
        }
        for value in data.search {
            if value.expires.is_none_or(|expires| expires > now) && !search.contains(&value.value) {
                search.push(value.value);
            }
        }
    }
    let servers = order_servers(&dhcp_servers, &dhcp6_servers, &ra_servers);
    let result =
        super::files::write_resolv_conf(Path::new("/run/clankerd-resolver"), &servers, &search);
    match &result {
        Ok(()) => {
            fs::write(state.join("resolver-ready"), b"")?;
            let _ = fs::remove_file(state.join("resolver-error"));
        }
        Err(error) => {
            let _ = fs::remove_file(state.join("resolver-ready"));
            let _ = fs::write(state.join("resolver-error"), error.to_string());
        }
    }
    result
}

pub fn resolver_healthy() -> bool {
    Path::new(STATE).join("resolver-ready").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn servers(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn servers_alternate_starting_with_ipv6() {
        let ordered = order_servers(
            &servers(&["10.0.0.1", "10.0.0.2", "10.0.0.3"]),
            &servers(&["2001:db8::1", "2001:db8::2"]),
            &servers(&["2001:db8::3"]),
        );
        assert_eq!(
            ordered,
            servers(&[
                "2001:db8::1",
                "10.0.0.1",
                "2001:db8::2",
                "10.0.0.2",
                "2001:db8::3",
                "10.0.0.3",
            ])
        );
    }

    #[test]
    fn dhcp6_servers_come_before_ra_servers() {
        let ordered = order_servers(
            &servers(&["1.1.1.1"]),
            &servers(&["2001:db8::10"]),
            &servers(&["2001:db8::20", "2001:db8::30"]),
        );
        assert_eq!(
            ordered,
            servers(&["2001:db8::10", "1.1.1.1", "2001:db8::20", "2001:db8::30",])
        );
    }

    #[test]
    fn a_server_learned_twice_is_listed_once_by_parsed_address() {
        let ordered = order_servers(
            &servers(&["10.0.0.1", "10.0.0.1", "1.1.1.1"]),
            &servers(&["fe80::1%eth0"]),
            &servers(&["fe80::1", "fe80::1%eth0"]),
        );
        assert_eq!(ordered, servers(&["fe80::1%eth0", "10.0.0.1", "1.1.1.1"]));
    }

    #[test]
    fn single_family_lists_just_that_family() {
        assert_eq!(
            order_servers(&servers(&["10.0.0.1", "10.0.0.2"]), &[], &[],),
            servers(&["10.0.0.1", "10.0.0.2"])
        );
        assert_eq!(
            order_servers(&[], &servers(&["2001:db8::1"]), &servers(&["2001:db8::2"]),),
            servers(&["2001:db8::1", "2001:db8::2"])
        );
        assert!(order_servers(&[], &[], &[]).is_empty());
    }

    #[test]
    fn rest_of_longer_family_follows_when_the_other_runs_out() {
        assert_eq!(
            order_servers(
                &servers(&["10.0.0.1", "10.0.0.2", "10.0.0.3"]),
                &servers(&["2001:db8::1"]),
                &[],
            ),
            servers(&["2001:db8::1", "10.0.0.1", "10.0.0.2", "10.0.0.3",])
        );
        assert_eq!(
            order_servers(
                &servers(&["10.0.0.1"]),
                &servers(&["2001:db8::1", "2001:db8::2"]),
                &servers(&["2001:db8::3"]),
            ),
            servers(&["2001:db8::1", "10.0.0.1", "2001:db8::2", "2001:db8::3",])
        );
    }
}
