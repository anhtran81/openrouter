use std::os::unix::io::AsRawFd;
use socket2::{Domain, Protocol, Socket, Type};

// ============================================================================
// Kernel socket option constants (Linux)
// Source: linux/in.h, linux/in6.h
// ============================================================================

/// IP_TTL (linux/in.h) — set outbound IPv4 TTL for all packets on socket.
const IP_TTL: libc::c_int = 2;

/// IP_MINTTL (linux/in.h) — drop inbound IPv4 packets with TTL < value.
/// Enforced by kernel on receipt; provides protection against off-path injection.
const IP_MINTTL: libc::c_int = 21;

/// IPV6_MINHOPCOUNT (linux/in6.h) — drop inbound IPv6 packets with hop count < value.
/// IPv6 equivalent of IP_MINTTL.
const IPV6_MINHOPCOUNT: libc::c_int = 73;

// ============================================================================
// set_gtsm_options_v4 — apply GTSM socket options on an IPv4 TCP socket
// ============================================================================

/// Apply GTSM (RFC 5082) TTL security options to an IPv4 TCP socket.
///
/// Sets:
/// - IP_TTL=255: all outbound packets sent with TTL=255 (max hop count)
/// - IP_MINTTL=255: inbound packets with TTL < 255 are silently dropped by kernel
///
/// Must be called BEFORE connect() (outgoing) or BEFORE listen() (listener).
/// The socket must be an IPv4 socket; IPv6 sockets must use `set_gtsm_options_v6`.
pub(crate) fn set_gtsm_options_v4(socket: &Socket) -> std::io::Result<()> {
    let fd = socket.as_raw_fd();
    let val255: libc::c_int = 255;
    let optlen = std::mem::size_of::<libc::c_int>() as libc::socklen_t;

    // Set IP_TTL=255: outbound BGP segments have TTL=255.
    let ret = unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            IP_TTL,
            &val255 as *const libc::c_int as *const libc::c_void,
            optlen,
        )
    };
    if ret != 0 {
        return Err(std::io::Error::last_os_error());
    }

    // Set IP_MINTTL=255: kernel drops inbound packets with TTL < 255.
    // This enforces single-hop BGP adjacency at the network level.
    let ret = unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            IP_MINTTL,
            &val255 as *const libc::c_int as *const libc::c_void,
            optlen,
        )
    };
    if ret != 0 {
        return Err(std::io::Error::last_os_error());
    }

    Ok(())
}

// ============================================================================
// set_gtsm_options_v6 — apply GTSM socket options on an IPv6 TCP socket
// ============================================================================

/// Apply GTSM (RFC 5082) hop count security options to an IPv6 TCP socket.
///
/// Sets:
/// - IPV6_MINHOPCOUNT=255: inbound IPv6 packets with hop count < 255 are dropped by kernel
///
/// Note: IPv6 outbound hop limit is typically set via IPV6_UNICAST_HOPS separately.
/// The kernel GTSM enforcement is one-sided on IPV6_MINHOPCOUNT without needing
/// to explicitly set the outbound hop limit (default 64 is NOT 255, but BGP over
/// IPv6 GTSM still requires it — see RFC 5082 §5).
///
/// Must be called BEFORE connect() (outgoing) or BEFORE listen() (listener).
pub(crate) fn set_gtsm_options_v6(socket: &Socket) -> std::io::Result<()> {
    let fd = socket.as_raw_fd();
    let val255: libc::c_int = 255;
    let optlen = std::mem::size_of::<libc::c_int>() as libc::socklen_t;

    // Set IPV6_MINHOPCOUNT=255: kernel drops inbound IPv6 packets with hop count < 255.
    let ret = unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IPV6,
            IPV6_MINHOPCOUNT,
            &val255 as *const libc::c_int as *const libc::c_void,
            optlen,
        )
    };
    if ret != 0 {
        return Err(std::io::Error::last_os_error());
    }

    Ok(())
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify set_gtsm_options_v4 calls setsockopt on an IPv4 socket without error.
    /// Requires CAP_NET_ADMIN or root (IP_MINTTL requires privilege on some kernels).
    /// Run: cargo test -- --include-ignored
    #[test]
    #[ignore]
    fn set_gtsm_options_v4_on_socket() {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))
            .expect("failed to create IPv4 socket");
        let result = set_gtsm_options_v4(&socket);
        assert!(
            result.is_ok(),
            "set_gtsm_options_v4 failed: {:?}",
            result
        );
    }

    /// Verify set_gtsm_options_v6 calls setsockopt on an IPv6 socket without error.
    /// Requires CAP_NET_ADMIN or root (IPV6_MINHOPCOUNT requires privilege on some kernels).
    /// Run: cargo test -- --include-ignored
    #[test]
    #[ignore]
    fn set_gtsm_options_v6_on_socket() {
        let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))
            .expect("failed to create IPv6 socket");
        let result = set_gtsm_options_v6(&socket);
        assert!(
            result.is_ok(),
            "set_gtsm_options_v6 failed: {:?}",
            result
        );
    }

    /// Verify that the GTSM constants match the expected kernel values.
    /// This documents the kernel ABI and prevents accidental breakage.
    #[test]
    fn gtsm_constants_have_correct_values() {
        assert_eq!(IP_TTL, 2, "IP_TTL should be 2 (linux/in.h)");
        assert_eq!(IP_MINTTL, 21, "IP_MINTTL should be 21 (linux/in.h)");
        assert_eq!(IPV6_MINHOPCOUNT, 73, "IPV6_MINHOPCOUNT should be 73 (linux/in6.h)");
    }
}
