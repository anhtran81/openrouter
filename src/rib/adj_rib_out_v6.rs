use std::collections::HashMap;
use std::net::SocketAddr;
use crate::rib::types::RouteV6;

/// Stores per-peer outbound IPv6 routes (Adj-RIB-Out per RFC 4271 §3.2, IPv6 AFI).
///
/// Each peer has a Vec<RouteV6> representing the routes to be advertised to it.
pub struct AdjRibOutV6 {
    tables: HashMap<SocketAddr, Vec<RouteV6>>,
}

impl AdjRibOutV6 {
    pub fn new() -> Self {
        Self { tables: HashMap::new() }
    }

    /// Set (replace) the full set of routes for this peer.
    pub fn set_routes(&mut self, peer: SocketAddr, routes: Vec<RouteV6>) {
        self.tables.insert(peer, routes);
    }

    /// Get the routes for this peer, or None if the peer has no entry.
    pub fn get_routes(&self, peer: SocketAddr) -> Option<&Vec<RouteV6>> {
        self.tables.get(&peer)
    }

    /// Remove all routes for this peer.
    pub fn remove_peer(&mut self, peer: SocketAddr) {
        self.tables.remove(&peer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rib::types::{RouteV6, RouteSource, PeerInfo};
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;
    use ipnetwork::Ipv6Network;

    fn peer_a() -> SocketAddr {
        SocketAddr::from_str("[2001:db8::1]:179").unwrap()
    }

    fn peer_b() -> SocketAddr {
        SocketAddr::from_str("[2001:db8::2]:179").unwrap()
    }

    fn make_route() -> RouteV6 {
        let prefix = Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap();
        RouteV6 {
            prefix,
            attributes: vec![],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: PeerInfo {
                peer_addr: SocketAddr::from_str("[2001:db8::1]:179").unwrap(),
                bgp_id: Ipv4Addr::new(10, 0, 0, 1),
                remote_as: 65001,
                peer_is_4byte: true,
                peer_supports_route_refresh: true,
                peer_supports_gr: false,
                peer_supports_enhanced_route_refresh: false,
                peer_supports_ipv6_unicast: true,
                peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
            },
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn set_routes_then_get_routes_returns_same() {
        let mut rib = AdjRibOutV6::new();
        let routes = vec![make_route(), make_route()];
        rib.set_routes(peer_a(), routes);
        let got = rib.get_routes(peer_a()).expect("should have routes");
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn set_routes_with_empty_vec() {
        let mut rib = AdjRibOutV6::new();
        rib.set_routes(peer_a(), vec![]);
        let got = rib.get_routes(peer_a()).expect("entry exists even if empty");
        assert!(got.is_empty());
    }

    #[test]
    fn remove_peer_returns_none_on_get() {
        let mut rib = AdjRibOutV6::new();
        rib.set_routes(peer_a(), vec![make_route()]);
        rib.remove_peer(peer_a());
        assert!(rib.get_routes(peer_a()).is_none());
    }

    #[test]
    fn get_routes_none_when_never_set() {
        let rib = AdjRibOutV6::new();
        assert!(rib.get_routes(peer_b()).is_none());
    }

    #[test]
    fn set_routes_replaces_previous() {
        let mut rib = AdjRibOutV6::new();
        rib.set_routes(peer_a(), vec![make_route(), make_route()]);
        rib.set_routes(peer_a(), vec![make_route()]);
        let got = rib.get_routes(peer_a()).expect("routes exist");
        assert_eq!(got.len(), 1);
    }
}
