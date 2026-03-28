use crate::rib::types::RouteV6;
use std::collections::HashMap;
use std::net::SocketAddr;

/// Stores per-peer outbound IPv6 routes (Adj-RIB-Out per RFC 4271 §3.2, IPv6 AFI).
///
/// Each peer has a Vec<RouteV6> representing the routes to be advertised to it.
/// For Add-Path send-capable peers, a parallel add_path_tables stores
/// Vec<(path_id, RouteV6)> with locally-assigned path IDs (RFC 7911).
pub(crate) struct AdjRibOutV6 {
    tables: HashMap<SocketAddr, Vec<RouteV6>>,
    /// RFC 7911: per-peer add-path routes with locally-assigned path IDs.
    /// Only populated for peers with peer_add_path_send_ipv6=true.
    add_path_tables: HashMap<SocketAddr, Vec<(u32, RouteV6)>>,
}

impl Default for AdjRibOutV6 {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl AdjRibOutV6 {
    pub(crate) fn new() -> Self {
        Self {
            tables: HashMap::new(),
            add_path_tables: HashMap::new(),
        }
    }

    /// Set (replace) the full set of routes for this peer.
    pub(crate) fn set_routes(&mut self, peer: SocketAddr, routes: Vec<RouteV6>) {
        self.tables.insert(peer, routes);
    }

    /// Get the routes for this peer, or None if the peer has no entry.
    pub(crate) fn get_routes(&self, peer: SocketAddr) -> Option<&Vec<RouteV6>> {
        self.tables.get(&peer)
    }

    /// RFC 7911: Set (replace) the add-path routes for this peer.
    /// Each entry is (locally_assigned_path_id, route).
    pub(crate) fn set_routes_add_path(&mut self, peer: SocketAddr, routes: Vec<(u32, RouteV6)>) {
        self.add_path_tables.insert(peer, routes);
    }

    /// RFC 7911: Get the add-path routes for this peer, or None if not set.
    pub(crate) fn get_routes_add_path(&self, peer: SocketAddr) -> Option<&Vec<(u32, RouteV6)>> {
        self.add_path_tables.get(&peer)
    }

    /// Remove all routes for this peer (both normal and add-path tables).
    pub(crate) fn remove_peer(&mut self, peer: SocketAddr) {
        self.tables.remove(&peer);
        self.add_path_tables.remove(&peer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rib::types::{PeerInfo, RouteSource, RouteV6};
    use ipnetwork::Ipv6Network;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;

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
        let got = rib
            .get_routes(peer_a())
            .expect("entry exists even if empty");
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

    // ─── Add-Path storage tests (IPv6) ─────────────────────────────────

    #[test]
    fn set_routes_add_path_v6_stores_vec_with_path_ids() {
        let mut rib = AdjRibOutV6::new();
        let routes = vec![(1u32, make_route()), (2u32, make_route())];
        rib.set_routes_add_path(peer_a(), routes);
        let got = rib
            .get_routes_add_path(peer_a())
            .expect("should have add-path routes");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, 1u32);
        assert_eq!(got[1].0, 2u32);
    }

    #[test]
    fn get_routes_add_path_v6_none_when_never_set() {
        let rib = AdjRibOutV6::new();
        assert!(rib.get_routes_add_path(peer_b()).is_none());
    }

    #[test]
    fn remove_peer_v6_clears_both_normal_and_add_path_tables() {
        let mut rib = AdjRibOutV6::new();
        rib.set_routes(peer_a(), vec![make_route()]);
        rib.set_routes_add_path(peer_a(), vec![(1u32, make_route())]);
        rib.remove_peer(peer_a());
        assert!(rib.get_routes(peer_a()).is_none());
        assert!(rib.get_routes_add_path(peer_a()).is_none());
    }
}
