//! Local LAN IPv4 and Tailscale (`100.64.0.0/10`) interface detection plus local hostname
//! lookup for QR pairing payloads and Bonjour advertisement (`ADR-0015`).

use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedHosts {
    pub primary_host: String,
    pub fallback_hosts: Vec<String>,
}

/// Classifies an IPv4 address as a Tailscale CGNAT address (`100.64.0.0/10`).
pub fn is_tailscale_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

/// Classifies an IPv4 address as an RFC 1918 private LAN address.
pub fn is_private_lan_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
}

/// Given an arbitrary list of active non-loopback IPv4 addresses, picks the best primary host
/// (preferring RFC 1918 LAN IPv4, then Tailscale `100.64.0.0/10`, then other routable IPv4,
/// falling back to `127.0.0.1`) and populates `fallback_hosts` with remaining unique addresses
/// (putting Tailscale first in fallbacks for restricted school Wi-Fi networks).
pub fn select_hosts_from_ipv4s(ips: &[Ipv4Addr]) -> DetectedHosts {
    let mut lan: Vec<Ipv4Addr> = Vec::new();
    let mut tailscale: Vec<Ipv4Addr> = Vec::new();
    let mut other: Vec<Ipv4Addr> = Vec::new();

    for &ip in ips {
        if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() {
            continue;
        }
        if is_private_lan_ipv4(ip) {
            if !lan.contains(&ip) {
                lan.push(ip);
            }
        } else if is_tailscale_ipv4(ip) {
            if !tailscale.contains(&ip) {
                tailscale.push(ip);
            }
        } else if !other.contains(&ip) {
            other.push(ip);
        }
    }

    let mut ordered = Vec::with_capacity(lan.len() + tailscale.len() + other.len());
    ordered.extend(lan);
    ordered.extend(tailscale);
    ordered.extend(other);

    if let Some((first, rest)) = ordered.split_first() {
        DetectedHosts {
            primary_host: first.to_string(),
            fallback_hosts: rest.iter().map(ToString::to_string).collect(),
        }
    } else {
        DetectedHosts {
            primary_host: "127.0.0.1".to_string(),
            fallback_hosts: Vec::new(),
        }
    }
}

/// Inspects active OS network interfaces via `getifaddrs` (on Unix) to return the MacBook's
/// current LAN IP and Tailscale fallback IP.
pub fn detect_local_hosts() -> DetectedHosts {
    select_hosts_from_ipv4s(&enumerate_active_ipv4s())
}

#[cfg(unix)]
fn enumerate_active_ipv4s() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 || ifap.is_null() {
            return out;
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            let is_up = (ifa.ifa_flags as i32 & libc::IFF_UP) != 0;
            let is_running = (ifa.ifa_flags as i32 & libc::IFF_RUNNING) != 0;
            if is_up && is_running && !ifa.ifa_addr.is_null() {
                let sa_family = (*ifa.ifa_addr).sa_family as i32;
                if sa_family == libc::AF_INET {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    out.push(ip);
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(ifap);
    }
    out
}

#[cfg(not(unix))]
fn enumerate_active_ipv4s() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// Returns a clean human-readable local machine name (e.g. `"Scotts-MacBook-Pro"` or `"MacBook"`).
pub fn local_device_name() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
        if rc == 0 {
            let nul_pos = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            if let Ok(raw) = std::str::from_utf8(&buf[..nul_pos]) {
                let cleaned = raw.trim().trim_end_matches(".local").trim();
                if !cleaned.is_empty() {
                    return cleaned.to_string();
                }
            }
        }
    }
    "MacBook".to_string()
}
