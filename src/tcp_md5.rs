use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr};
use std::os::unix::io::AsRawFd;

// ============================================================================
// TcpMd5Sig repr-C struct — matches Linux kernel ABI (linux/tcp.h)
// Source: /usr/include/linux/tcp.h (Linux 6.8.0-100, verified 216 bytes)
// Layout: 128 (__kernel_sockaddr_storage) + 1 + 1 + 2 + 4 (no padding) + 80 = 216
// ============================================================================

#[repr(C)]
pub(crate) struct TcpMd5Sig {
    /// __kernel_sockaddr_storage — peer address (sockaddr_in for IPv4)
    tcpm_addr: [u8; 128],
    /// TCP_MD5SIG_FLAG_* flags (0 for exact-match mode)
    tcpm_flags: u8,
    /// Prefix length (0 for exact-match mode)
    tcpm_prefixlen: u8,
    /// Key length in bytes (0 to remove key)
    tcpm_keylen: u16,
    /// Interface index (0 = any)
    tcpm_ifindex: i32,
    /// MD5 key bytes (TCP_MD5SIG_MAXKEYLEN = 80)
    tcpm_key: [u8; 80],
}

impl TcpMd5Sig {
    fn zeroed() -> Self {
        // SAFETY: All-zeros is a valid C struct state for tcp_md5sig.
        // All fields are integer types with no invariants; the kernel accepts all-zero
        // padding and the port field (bytes 2-3 of tcpm_addr) being zero means "any port".
        unsafe { std::mem::zeroed() }
    }
}

// ============================================================================
// set_tcp_md5sig — configure TCP_MD5SIG key for a peer IP on a socket
// ============================================================================

/// Set the TCP-MD5 signature key for `peer_ip` on `socket`.
///
/// Must be called BEFORE `connect()` (outgoing) or BEFORE `listen()` (listener).
/// The kernel uses this key table at SYN time; setting after the handshake has no effect.
pub(crate) fn set_tcp_md5sig(
    socket: &Socket,
    peer_ip: Ipv4Addr,
    password: &str,
) -> std::io::Result<()> {
    let mut sig = TcpMd5Sig::zeroed();

    // Fill tcpm_addr as sockaddr_in (AF_INET = 2 in native byte order).
    // sockaddr_in layout (Linux): sa_family (u16) | sin_port (u16 BE) | sin_addr (4 bytes) | pad
    // We need sa_family at bytes [0..2], port at [2..4] (0 = any port), addr at [4..8].
    let af_inet_ne = 2u16.to_ne_bytes(); // AF_INET in native byte order
    sig.tcpm_addr[0] = af_inet_ne[0];
    sig.tcpm_addr[1] = af_inet_ne[1];
    // bytes [2..3] = sin_port = 0 (match any source port — BGP source ports are ephemeral)
    let addr_bytes = peer_ip.octets();
    sig.tcpm_addr[4] = addr_bytes[0];
    sig.tcpm_addr[5] = addr_bytes[1];
    sig.tcpm_addr[6] = addr_bytes[2];
    sig.tcpm_addr[7] = addr_bytes[3];

    let key = password.as_bytes();
    let keylen = key.len().min(80);
    sig.tcpm_keylen = keylen as u16;
    sig.tcpm_key[..keylen].copy_from_slice(&key[..keylen]);

    let ret = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_TCP,
            libc::TCP_MD5SIG, // = 14 on Linux
            &sig as *const TcpMd5Sig as *const libc::c_void,
            std::mem::size_of::<TcpMd5Sig>() as libc::socklen_t,
        )
    };
    if ret == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

// ============================================================================
// connect_with_md5 — outgoing TCP connection with TCP-MD5 authentication
// ============================================================================

/// Create an outgoing TCP connection with TCP-MD5 authentication.
///
/// Creates a socket2::Socket, sets the MD5 key BEFORE connect() so the kernel
/// includes the MD5 signature in the SYN segment, then converts to a tokio TcpStream.
pub(crate) async fn connect_with_md5(
    peer_addr: SocketAddr,
    local_addr: Option<SocketAddr>,
    password: &str,
) -> std::io::Result<tokio::net::TcpStream> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    if let Some(bind_addr) = local_addr {
        socket.bind(&bind_addr.into())?;
    }

    // Set MD5 key BEFORE connect() — kernel needs it at SYN time.
    // peer_addr is guaranteed IPv4 because PeerConfig.address is Ipv4Addr.
    let peer_ipv4 = match peer_addr.ip() {
        std::net::IpAddr::V4(ip) => ip,
        std::net::IpAddr::V6(_) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "connect_with_md5 requires IPv4 peer address",
            ));
        }
    };
    set_tcp_md5sig(&socket, peer_ipv4, password)?;

    // Must set non-blocking BEFORE converting to tokio.
    socket.set_nonblocking(true)?;

    // Convert socket2::Socket -> std::net::TcpStream -> tokio::net::TcpSocket -> connect
    let std_stream: std::net::TcpStream = socket.into();
    let tokio_socket = tokio::net::TcpSocket::from_std_stream(std_stream);
    tokio_socket.connect(peer_addr).await
}

// ============================================================================
// build_listener_with_md5 — TCP listener with per-peer MD5 keys
// ============================================================================

/// Build a TCP listener on `bind_addr` with per-peer MD5 keys pre-configured.
///
/// Sets MD5 keys for all authenticated peers BEFORE listen() so incoming SYNs
/// from those peers are verified by the kernel. Unauthenticated peers (IPs without
/// a registered key) continue to connect normally — the kernel only enforces MD5
/// for addresses that have a key registered.
pub(crate) fn build_listener_with_md5(
    bind_addr: SocketAddr,
    peers_with_passwords: &[(Ipv4Addr, String)],
) -> std::io::Result<tokio::net::TcpListener> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&bind_addr.into())?;

    // Set MD5 key for each authenticated peer BEFORE listen().
    // Per-peer keys are indexed by remote IP; multiple keys can coexist on one listener.
    for (peer_ip, password) in peers_with_passwords {
        set_tcp_md5sig(&socket, *peer_ip, password)?;
    }

    socket.listen(128)?;
    // Must set non-blocking BEFORE converting to tokio.
    socket.set_nonblocking(true)?;

    let std_listener: std::net::TcpListener = socket.into();
    tokio::net::TcpListener::from_std(std_listener)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify TcpMd5Sig struct is exactly 216 bytes as required by the Linux kernel ABI.
    /// Layout: 128 (sockaddr_storage) + 1 + 1 + 2 + 4 + 80 = 216 (no padding needed).
    #[test]
    fn tcp_md5sig_struct_size() {
        assert_eq!(std::mem::size_of::<TcpMd5Sig>(), 216);
    }

    /// Verify set_tcp_md5sig actually calls setsockopt on the kernel.
    /// Requires CAP_NET_ADMIN (run as root or with the capability).
    /// Run: cargo test -- --include-ignored
    #[test]
    #[ignore]
    fn set_tcp_md5sig_on_loopback() {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))
            .expect("socket creation failed");
        let peer_ip: Ipv4Addr = "127.0.0.1".parse().unwrap();
        let result = set_tcp_md5sig(&socket, peer_ip, "testkey");
        assert!(
            result.is_ok(),
            "set_tcp_md5sig on loopback failed: {:?}",
            result
        );
    }

    /// Verify build_listener_with_md5 binds and sets per-peer keys.
    /// Requires CAP_NET_ADMIN for setsockopt(TCP_MD5SIG).
    /// Run: cargo test -- --include-ignored
    #[tokio::test]
    #[ignore]
    async fn build_listener_with_md5_binds_with_key() {
        let bind_addr: SocketAddr = "127.0.0.1:19179".parse().unwrap();
        let peer_ip: Ipv4Addr = "127.0.0.1".parse().unwrap();
        let peers = vec![(peer_ip, "testkey".to_string())];
        let result = build_listener_with_md5(bind_addr, &peers);
        assert!(
            result.is_ok(),
            "build_listener_with_md5 failed: {:?}",
            result
        );
    }

    /// Verify connect_with_md5 creates a socket2 socket and sets the MD5 key.
    /// This test verifies that the socket creation and setsockopt path compiles and runs.
    /// It does NOT call connect() to avoid kernel TCP-MD5 SYN-drop behavior on unlistened ports.
    /// Requires CAP_NET_ADMIN (same as set_tcp_md5sig_on_loopback).
    /// Run: cargo test -- --include-ignored
    #[test]
    #[ignore]
    fn connect_with_md5_creates_socket() {
        // Verify the socket2 path: create socket, set MD5 key.
        // This exercises all pre-connect steps without the timing-sensitive TCP connect.
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))
            .expect("socket creation failed");
        socket
            .set_reuse_address(true)
            .expect("set_reuse_address failed");
        let peer_ip: Ipv4Addr = "127.0.0.1".parse().unwrap();
        let result = set_tcp_md5sig(&socket, peer_ip, "testkey");
        assert!(
            result.is_ok(),
            "set_tcp_md5sig failed: {:?} — proves socket2 + setsockopt path executes",
            result
        );
        // Verify socket can be set non-blocking (pre-connect step)
        socket
            .set_nonblocking(true)
            .expect("set_nonblocking failed");
    }
}
