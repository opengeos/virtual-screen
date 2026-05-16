use std::net::IpAddr;
use std::process::Command;

use if_addrs::{get_if_addrs, IfAddr};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NetworkInterface {
    pub name: String,
    pub address: IpAddr,
    pub is_loopback: bool,
}

pub fn list_network_interfaces() -> Result<Vec<NetworkInterface>, String> {
    let mut interfaces = get_if_addrs()
        .map_err(|err| format!("failed to list network interfaces: {err}"))?
        .into_iter()
        .filter_map(|interface| {
            let is_loopback = interface.is_loopback();
            let address = match interface.addr {
                IfAddr::V4(addr) => IpAddr::V4(addr.ip),
                IfAddr::V6(addr) => IpAddr::V6(addr.ip),
            };

            if address.is_unspecified() {
                return None;
            }

            Some(NetworkInterface {
                name: interface.name,
                address,
                is_loopback,
            })
        })
        .collect::<Vec<_>>();

    interfaces.sort_by(|left, right| {
        left.is_loopback
            .cmp(&right.is_loopback)
            .then(left.name.cmp(&right.name))
    });
    interfaces.dedup_by(|left, right| left.name == right.name && left.address == right.address);

    if interfaces.is_empty() {
        interfaces = fallback_interfaces();
    }

    if interfaces.is_empty() {
        interfaces.push(NetworkInterface {
            name: "localhost".to_string(),
            address: IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            is_loopback: true,
        });
    }

    Ok(interfaces)
}

fn fallback_interfaces() -> Vec<NetworkInterface> {
    let mut interfaces = interfaces_from_ip_addr_show();
    interfaces.extend(interfaces_from_hostname_i());

    interfaces.retain(|item| !item.address.is_unspecified());
    interfaces.sort_by(|left, right| {
        left.is_loopback
            .cmp(&right.is_loopback)
            .then(left.name.cmp(&right.name))
    });
    interfaces.dedup_by(|left, right| left.name == right.name && left.address == right.address);
    interfaces
}

fn interfaces_from_ip_addr_show() -> Vec<NetworkInterface> {
    let output = Command::new("ip")
        .args(["-o", "addr", "show", "up", "scope", "global"])
        .output();

    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(parse_ip_addr_show_line)
        .collect()
}

fn parse_ip_addr_show_line(line: &str) -> Option<NetworkInterface> {
    let parts = line.split_whitespace().collect::<Vec<_>>();
    if parts.len() < 4 {
        return None;
    }

    let name = parts.get(1)?.trim_end_matches(':').to_string();
    let cidr = parts.get(3)?;
    let address = cidr.split('/').next()?.parse::<IpAddr>().ok()?;

    Some(NetworkInterface {
        name,
        is_loopback: address.is_loopback(),
        address,
    })
}

fn interfaces_from_hostname_i() -> Vec<NetworkInterface> {
    let output = Command::new("hostname").arg("-I").output();

    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }

    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter_map(|token| token.parse::<IpAddr>().ok())
        .map(|address| NetworkInterface {
            name: "auto".to_string(),
            address,
            is_loopback: address.is_loopback(),
        })
        .collect()
}

pub fn select_bind_address(
    interfaces: &[NetworkInterface],
    interface_name: Option<&str>,
) -> Result<IpAddr, String> {
    if let Some(name) = interface_name {
        return interfaces
            .iter()
            .find(|interface| interface.name == name)
            .map(|interface| interface.address)
            .ok_or_else(|| format!("network interface not found: {name}"));
    }

    interfaces
        .iter()
        .find(|interface| !interface.is_loopback)
        .or_else(|| interfaces.first())
        .map(|interface| interface.address)
        .ok_or_else(|| "no network interface is available".to_string())
}

pub fn format_url_host(address: IpAddr) -> String {
    match address {
        IpAddr::V4(value) => value.to_string(),
        IpAddr::V6(value) => format!("[{value}]"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn selects_requested_interface() {
        let interfaces = vec![
            NetworkInterface {
                name: "lo".to_string(),
                address: IpAddr::V4(Ipv4Addr::LOCALHOST),
                is_loopback: true,
            },
            NetworkInterface {
                name: "wlan0".to_string(),
                address: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5)),
                is_loopback: false,
            },
        ];

        assert_eq!(
            select_bind_address(&interfaces, Some("wlan0")).unwrap(),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5))
        );
    }

    #[test]
    fn parses_ip_addr_show_line() {
        let parsed = parse_ip_addr_show_line(
            "2: enp128s31f6    inet 192.168.6.190/24 brd 192.168.6.255 scope global dynamic enp128s31f6",
        )
        .expect("line should parse");

        assert_eq!(parsed.name, "enp128s31f6");
        assert_eq!(parsed.address, IpAddr::V4(Ipv4Addr::new(192, 168, 6, 190)));
        assert!(!parsed.is_loopback);
    }
}
