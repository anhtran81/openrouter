use std::collections::HashMap;
use std::net::SocketAddr;

/// Allocates locally-unique path IDs per (peer, AFI, SAFI) for outbound Add-Path.
/// IDs start at 1 (path_id=0 is reserved for non-Add-Path). Monotonically increasing.
/// Per RFC 7911: path IDs are per-session, not global.
pub(crate) struct PathIdAllocator {
    counters: HashMap<(SocketAddr, u16, u8), u32>,
}

impl Default for PathIdAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl PathIdAllocator {
    pub(crate) fn new() -> Self {
        Self {
            counters: HashMap::new(),
        }
    }

    /// Returns the next path ID for this (peer, AFI, SAFI) tuple.
    pub(crate) fn next_id(&mut self, peer: SocketAddr, afi: u16, safi: u8) -> u32 {
        let counter = self.counters.entry((peer, afi, safi)).or_insert(0);
        *counter += 1;
        *counter
    }

    /// Reset all counters for a peer (called on session teardown).
    pub(crate) fn reset_peer(&mut self, peer: SocketAddr) {
        self.counters.retain(|(p, _, _), _| *p != peer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn peer_a() -> SocketAddr {
        SocketAddr::from_str("10.0.0.1:179").unwrap()
    }

    fn peer_b() -> SocketAddr {
        SocketAddr::from_str("10.0.0.2:179").unwrap()
    }

    #[test]
    fn first_id_is_one() {
        let mut alloc = PathIdAllocator::new();
        let id = alloc.next_id(peer_a(), 1, 1);
        assert_eq!(id, 1, "First path ID should be 1");
    }

    #[test]
    fn ids_increment_monotonically() {
        let mut alloc = PathIdAllocator::new();
        let id1 = alloc.next_id(peer_a(), 1, 1);
        let id2 = alloc.next_id(peer_a(), 1, 1);
        let id3 = alloc.next_id(peer_a(), 1, 1);
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(id3, 3);
    }

    #[test]
    fn different_peers_have_independent_counters() {
        let mut alloc = PathIdAllocator::new();
        let a1 = alloc.next_id(peer_a(), 1, 1);
        let b1 = alloc.next_id(peer_b(), 1, 1);
        let a2 = alloc.next_id(peer_a(), 1, 1);
        let b2 = alloc.next_id(peer_b(), 1, 1);
        assert_eq!(a1, 1);
        assert_eq!(b1, 1); // independent — also starts at 1
        assert_eq!(a2, 2);
        assert_eq!(b2, 2);
    }

    #[test]
    fn different_afi_safi_have_independent_counters() {
        let mut alloc = PathIdAllocator::new();
        let ipv4 = alloc.next_id(peer_a(), 1, 1);
        let ipv6 = alloc.next_id(peer_a(), 2, 1);
        assert_eq!(ipv4, 1);
        assert_eq!(ipv6, 1); // different (AFI, SAFI) — independent counter
    }

    #[test]
    fn reset_peer_removes_all_counters_for_that_peer() {
        let mut alloc = PathIdAllocator::new();
        alloc.next_id(peer_a(), 1, 1);
        alloc.next_id(peer_a(), 2, 1);
        alloc.next_id(peer_b(), 1, 1);
        alloc.reset_peer(peer_a());
        // After reset, peer_a starts over at 1
        let id_after_reset = alloc.next_id(peer_a(), 1, 1);
        assert_eq!(id_after_reset, 1, "After reset, counter restarts at 1");
        // peer_b counter should be unaffected
        let peer_b_id = alloc.next_id(peer_b(), 1, 1);
        assert_eq!(peer_b_id, 2, "Peer B counter unaffected by peer A reset");
    }

    #[test]
    fn reset_peer_nonexistent_does_not_panic() {
        let mut alloc = PathIdAllocator::new();
        alloc.reset_peer(peer_a()); // should not panic
    }
}
