// Mycena patch (MIT, like the rest of this crate): skip interfaces where mDNS is
// pointless, such as cellular data links. See README-MYCENA.md.

use std::net::IpAddr;

/// True if `addr` belongs to an interface that is up, supports multicast and is
/// not point-to-point. Unknown addresses are accepted (upstream behaviour).
#[cfg(unix)]
pub(crate) fn is_mdns_capable(addr: IpAddr) -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr};

    let mut list = std::mem::MaybeUninit::<*mut libc::ifaddrs>::uninit();
    // SAFETY: getifaddrs writes a list head on success (return 0); we only read
    // it in that case and free it exactly once below.
    if unsafe { libc::getifaddrs(list.as_mut_ptr()) } != 0 {
        return true;
    }
    // SAFETY: initialised by the successful getifaddrs call above.
    let head = unsafe { list.assume_init() };

    let mut verdict = None;
    let mut cur = head;
    // SAFETY: `as_ref` maps null to None; non-null nodes and their `ifa_addr`
    // point into the list owned by `head`, which stays alive until freeifaddrs.
    while let Some(ifa) = unsafe { cur.as_ref() } {
        cur = ifa.ifa_next;
        let Some(sa) = (unsafe { ifa.ifa_addr.as_ref() }) else {
            continue;
        };
        let matches = match (i32::from(sa.sa_family), addr) {
            (libc::AF_INET, IpAddr::V4(want)) => {
                // SAFETY: family AF_INET means the sockaddr is a sockaddr_in.
                let sin = unsafe { &*(sa as *const libc::sockaddr).cast::<libc::sockaddr_in>() };
                Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)) == want
            }
            (libc::AF_INET6, IpAddr::V6(want)) => {
                // SAFETY: family AF_INET6 means the sockaddr is a sockaddr_in6.
                let sin6 = unsafe { &*(sa as *const libc::sockaddr).cast::<libc::sockaddr_in6>() };
                Ipv6Addr::from(sin6.sin6_addr.s6_addr) == want
            }
            _ => false,
        };
        if matches {
            let flags = ifa.ifa_flags as libc::c_int;
            verdict =
                Some(flags & libc::IFF_MULTICAST != 0 && flags & libc::IFF_POINTOPOINT == 0);
            break;
        }
    }
    // SAFETY: `head` came from a successful getifaddrs and is freed once.
    unsafe { libc::freeifaddrs(head) };
    verdict.unwrap_or(true)
}

#[cfg(not(unix))]
pub(crate) fn is_mdns_capable(_addr: IpAddr) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_address_is_accepted() {
        // TEST-NET-3, never assigned to a local interface.
        assert!(is_mdns_capable("203.0.113.77".parse().unwrap()));
    }
}
