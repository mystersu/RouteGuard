use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::process::Command;

use anyhow::{bail, Context, Result};
use ipnet::IpNet;

use crate::config::RouteRule;

#[derive(Debug, Clone)]
pub struct RouteSnapshot {
    pub query_ip: IpAddr,
    pub interface: Option<String>,
    pub gateway: Option<String>,
    pub missing: bool,
    pub raw_output: String,
}

pub fn interface_exists(interface: &str) -> bool {
    Command::new("/sbin/ifconfig")
        .arg(interface)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

pub fn current_route(rule: &RouteRule) -> Result<RouteSnapshot> {
    let subnet = rule.parsed_subnet()?;
    let query_ip = sample_ip_for_subnet(subnet);
    let family = route_family_flag(subnet);
    let output = Command::new("/sbin/route")
        .args(["-n", "get", family, &query_ip.to_string()])
        .output()
        .with_context(|| format!("failed to execute route get for {}", rule.subnet))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let combined = format!("{}{}", stdout, stderr);

    if !output.status.success() {
        if is_missing_route_message(&combined) {
            return Ok(RouteSnapshot {
                query_ip,
                interface: None,
                gateway: None,
                missing: true,
                raw_output: combined,
            });
        }

        bail!(
            "route get failed for {}: {}",
            rule.subnet,
            combined.trim()
        );
    }

    Ok(RouteSnapshot {
        query_ip,
        interface: extract_field(&combined, "interface"),
        gateway: extract_field(&combined, "gateway"),
        missing: false,
        raw_output: combined,
    })
}

pub fn route_matches(rule: &RouteRule, snapshot: &RouteSnapshot) -> bool {
    !snapshot.missing && snapshot.interface.as_deref() == Some(rule.target_interface.as_str())
}

pub fn repair_route(rule: &RouteRule) -> Result<()> {
    let subnet = rule.parsed_subnet()?;
    let family = route_family_flag(subnet);

    let delete_output = Command::new("/sbin/route")
        .args(["-n", "delete", family, "-net", rule.subnet.as_str()])
        .output()
        .with_context(|| format!("failed to delete route for {}", rule.subnet))?;

    if !delete_output.status.success() {
        let delete_message = String::from_utf8_lossy(&delete_output.stderr).to_string();
        if !is_missing_route_message(&delete_message) {
            bail!(
                "route delete failed for {}: {}",
                rule.subnet,
                delete_message.trim()
            );
        }
    }

    let add_output = Command::new("/sbin/route")
        .args([
            "-n",
            "add",
            family,
            "-net",
            rule.subnet.as_str(),
            "-interface",
            rule.target_interface.as_str(),
        ])
        .output()
        .with_context(|| {
            format!(
                "failed to add route for {} via {}",
                rule.subnet, rule.target_interface
            )
        })?;

    if !add_output.status.success() {
        let message = command_output_text(&add_output.stdout, &add_output.stderr);
        bail!(
            "route add failed for {} via {}: {}",
            rule.subnet,
            rule.target_interface,
            message.trim()
        );
    }

    Ok(())
}

fn route_family_flag(subnet: IpNet) -> &'static str {
    match subnet {
        IpNet::V4(_) => "-inet",
        IpNet::V6(_) => "-inet6",
    }
}

fn sample_ip_for_subnet(subnet: IpNet) -> IpAddr {
    match subnet {
        IpNet::V4(net) => {
            let raw = u32::from(net.network());
            let next = if net.prefix_len() < 32 {
                raw.saturating_add(1)
            } else {
                raw
            };
            IpAddr::V4(Ipv4Addr::from(next))
        }
        IpNet::V6(net) => {
            let raw = u128::from_be_bytes(net.network().octets());
            let next = if net.prefix_len() < 128 {
                raw.saturating_add(1)
            } else {
                raw
            };
            IpAddr::V6(Ipv6Addr::from(next.to_be_bytes()))
        }
    }
}

fn extract_field(output: &str, key: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let trimmed = line.trim();
        let (left, right) = trimmed.split_once(':')?;
        if left.trim() == key {
            Some(right.trim().to_string())
        } else {
            None
        }
    })
}

fn is_missing_route_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("not in table") || lower.contains("not been found")
}

fn command_output_text(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(stdout).to_string();
    text.push_str(&String::from_utf8_lossy(stderr));
    text
}
