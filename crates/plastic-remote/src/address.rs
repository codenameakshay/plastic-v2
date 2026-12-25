//! Where a phone can look for this Mac.
use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

fn interfaces() -> Vec<IpAddr> {
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return out;
    }
    let mut next = list;
    while let Some(entry) = unsafe { next.as_ref() } {
        next = entry.ifa_next;
        let up = entry.ifa_flags & (libc::IFF_UP | libc::IFF_LOOPBACK) as libc::c_uint == libc::IFF_UP as libc::c_uint;
        let Some(address) = (unsafe { entry.ifa_addr.as_ref() }).filter(|_| up) else { continue };
        match i32::from(address.sa_family) {
            libc::AF_INET => {
                let v4 = unsafe { *entry.ifa_addr.cast::<libc::sockaddr_in>() };
                out.push(IpAddr::V4(Ipv4Addr::from(u32::from_be(v4.sin_addr.s_addr))));
            }
            libc::AF_INET6 => {
                let v6 = unsafe { *entry.ifa_addr.cast::<libc::sockaddr_in6>() };
                out.push(IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.s6_addr)));
            }
            _ => {}
        }
    }
    unsafe { libc::freeifaddrs(list) };
    out
}

/// Tailscale and other overlay networks use the shared range 100.64.0.0/10, which works away from home.
pub fn is_overlay(ip: &IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64)
}

/// The Mac's name on the local network. It stays the same when the router hands out a new address.
fn local_name() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/scutil").args(["--get", "LocalHostName"]).output().ok()?;
    let name = String::from_utf8(out.stdout).ok()?;
    (out.status.success() && !name.trim().is_empty()).then(|| format!("{}.local", name.trim()))
}

/// Local network first, then addresses that also work away from home. `extra` holds the user's own
/// host names, such as a router's port forward or a tunnel, optionally with a port.
pub fn reachable(extra: &[String]) -> Vec<String> {
    let mut addresses: Vec<_> = interfaces().into_iter().filter(|ip| match ip {
        IpAddr::V4(v4) => !v4.is_link_local() && !v4.is_loopback() && !v4.is_unspecified(),
        // Global IPv6 can work from anywhere; link-local needs a zone that the phone does not share.
        IpAddr::V6(v6) => v6.segments()[0] & 0xe000 == 0x2000,
    }).collect();
    addresses.sort_by_key(|ip| (is_overlay(ip), ip.is_ipv6(), *ip));
    addresses.dedup();
    let mut seen = std::collections::HashSet::new();
    addresses.iter().map(|ip| match ip {
        IpAddr::V6(v6) => format!("[{v6}]"),
        IpAddr::V4(v4) => v4.to_string(),
    }).take(8).chain(local_name()).chain(extra.iter().cloned()).filter(|host| seen.insert(host.clone())).collect()
}

/// Whether something on this Mac, usually the macOS firewall, keeps phones out. It connects to the service
/// the way a phone does: loopback always works, so it says nothing.
pub fn blocked(port: u16) -> bool {
    use std::io::{Read, Write};
    let wait = std::time::Duration::from_secs(2);
    let Some(ip) = interfaces().into_iter().find(|ip| matches!(ip, IpAddr::V4(v4) if !v4.is_link_local())) else { return false };
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&(ip, port).into(), wait) else { return true };
    let _ = stream.set_read_timeout(Some(wait));
    // Not TLS, so a reachable service answers with an alert or hangs up at once.
    let _ = stream.write_all(b"are you there?\r\n");
    matches!(stream.read(&mut [0; 16]), Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

/// What to tell the user when `blocked` is true.
pub const BLOCKED: &str = "The macOS firewall is blocking iPhones. If macOS asks whether Plastic may accept incoming connections, choose Allow. Otherwise open System Settings › Network › Firewall › Options and allow plastic-preview.";

pub fn mac_name() -> String {
    let mut name = [0 as libc::c_char; 256];
    let ok = unsafe { libc::gethostname(name.as_mut_ptr(), name.len() - 1) } == 0;
    let host = if ok { unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into_owned() } else { String::new() };
    let short = host.split('.').next().unwrap_or_default().replace('-', " ");
    if short.trim().is_empty() { "Mac".into() } else { short }
}

pub(crate) fn escape(text: &str) -> String {
    text.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b':' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}
