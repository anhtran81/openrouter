use crate::rib::types::Route;
use std::collections::HashMap;
use std::net::SocketAddr;

/// Stores per-peer outbound routes (Adj-RIB-Out per RFC 4271 §3.2).
///
/// Each peer has a Vec<Route> representing the routes to be advertised to it.
/// For Add-Path send-capable peers, a parallel add_path_tables stores
/// Vec<(path_id, Route)> with locally-assigned path IDs (RFC 7911).
pub(crate) struct AdjRibOut {
    tables: HashMap<SocketAddr, Vec<Route>>,
    /// RFC 7911: per-peer add-path routes with locally-assigned path IDs.
    /// Only populated for peers with peer_add_path_send_ipv4=true.
    add_path_tables: HashMap<SocketAddr, Vec<(u32, Route)>>,
}

impl Default for AdjRibOut {
    fn default() -> Self {
        Self::new()
    }
}

impl AdjRibOut {
    pub(crate) fn new() -> Self {
        Self {
            tables: HashMap::new(),
            add_path_tables: HashMap::new(),
        }
    }

    /// Set (replace) the full set of routes for this peer.
    pub(crate) fn set_routes(&mut self, peer: SocketAddr, routes: Vec<Route>) {
        self.tables.insert(peer, routes);
    }

    /// Get the routes for this peer, or None if the peer has no entry.
    pub(crate) fn get_routes(&self, peer: SocketAddr) -> Option<&Vec<Route>> {
        self.tables.get(&peer)
    }

    /// RFC 7911: Set (replace) the add-path routes for this peer.
    /// Each entry is (locally_assigned_path_id, route).
    pub(crate) fn set_routes_add_path(&mut self, peer: SocketAddr, routes: Vec<(u32, Route)>) {
        self.add_path_tables.insert(peer, routes);
    }

    /// RFC 7911: Get the add-path routes for this peer, or None if not set.
    pub(crate) fn get_routes_add_path(&self, peer: SocketAddr) -> Option<&Vec<(u32, Route)>> {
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
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;

    fn peer_a() -> SocketAddr {
        SocketAddr::from_str("10.0.0.1:179").unwrap()
    }

    fn peer_b() -> SocketAddr {
        SocketAddr::from_str("10.0.0.2:179").unwrap()
    }

    fn make_route() -> Route {
        let prefix = Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap();
        Route {
            prefix,
            attributes: vec![],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: PeerInfo {
                peer_addr: SocketAddr::from_str("10.0.0.1:179").unwrap(),
                bgp_id: Ipv4Addr::new(10, 0, 0, 1),
                remote_as: 65001,
                peer_is_4byte: true,
                peer_supports_route_refresh: true,
                peer_supports_gr: false,
                peer_supports_enhanced_route_refresh: false,
                peer_supports_ipv6_unicast: false,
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
        let mut rib = AdjRibOut::new();
        let routes = vec![make_route(), make_route()];
        rib.set_routes(peer_a(), routes);
        let got = rib.get_routes(peer_a()).expect("should have routes");
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn set_routes_with_empty_vec() {
        let mut rib = AdjRibOut::new();
        rib.set_routes(peer_a(), vec![]);
        let got = rib
            .get_routes(peer_a())
            .expect("entry exists even if empty");
        assert!(got.is_empty());
    }

    #[test]
    fn remove_peer_returns_none_on_get() {
        let mut rib = AdjRibOut::new();
        rib.set_routes(peer_a(), vec![make_route()]);
        rib.remove_peer(peer_a());
        assert!(rib.get_routes(peer_a()).is_none());
    }

    #[test]
    fn get_routes_none_when_never_set() {
        let rib = AdjRibOut::new();
        assert!(rib.get_routes(peer_b()).is_none());
    }

    #[test]
    fn set_routes_replaces_previous() {
        let mut rib = AdjRibOut::new();
        rib.set_routes(peer_a(), vec![make_route(), make_route()]);
        rib.set_routes(peer_a(), vec![make_route()]);
        let got = rib.get_routes(peer_a()).expect("routes exist");
        assert_eq!(got.len(), 1);
    }

    // ─── Add-Path storage tests ─────────────────────────────────────────

    #[test]
    fn set_routes_add_path_stores_vec_with_path_ids() {
        let mut rib = AdjRibOut::new();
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
    fn get_routes_add_path_none_when_never_set() {
        let rib = AdjRibOut::new();
        assert!(rib.get_routes_add_path(peer_b()).is_none());
    }

    #[test]
    fn set_routes_add_path_replaces_previous() {
        let mut rib = AdjRibOut::new();
        rib.set_routes_add_path(peer_a(), vec![(1u32, make_route()), (2u32, make_route())]);
        rib.set_routes_add_path(peer_a(), vec![(99u32, make_route())]);
        let got = rib.get_routes_add_path(peer_a()).expect("routes exist");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, 99u32);
    }

    #[test]
    fn remove_peer_clears_both_normal_and_add_path_tables() {
        let mut rib = AdjRibOut::new();
        rib.set_routes(peer_a(), vec![make_route()]);
        rib.set_routes_add_path(peer_a(), vec![(1u32, make_route())]);
        rib.remove_peer(peer_a());
        assert!(rib.get_routes(peer_a()).is_none());
        assert!(rib.get_routes_add_path(peer_a()).is_none());
    }

    #[test]
    fn normal_routes_unaffected_by_add_path_storage() {
        let mut rib = AdjRibOut::new();
        rib.set_routes(peer_a(), vec![make_route()]);
        rib.set_routes_add_path(peer_a(), vec![(1u32, make_route()), (2u32, make_route())]);
        // Normal routes unchanged
        let normal = rib.get_routes(peer_a()).expect("normal routes exist");
        assert_eq!(normal.len(), 1);
        // Add-path routes independent
        let ap = rib
            .get_routes_add_path(peer_a())
            .expect("add-path routes exist");
        assert_eq!(ap.len(), 2);
    }
}
