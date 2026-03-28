use crate::rib::types::Route;
use ipnetwork::Ipv4Network;
use std::collections::HashMap;

/// Stores the best-path route per prefix (Loc-RIB per RFC 4271 §3.2).
///
/// Exactly one Route per prefix — the result of the decision process.
pub(crate) struct LocRib {
    table: HashMap<Ipv4Network, Route>,
}

impl Default for LocRib {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl LocRib {
    pub(crate) fn new() -> Self {
        Self {
            table: HashMap::new(),
        }
    }

    /// Insert or replace the best route for this prefix.
    pub(crate) fn insert_best(&mut self, prefix: Ipv4Network, route: Route) {
        self.table.insert(prefix, route);
    }

    /// Remove the best route for this prefix.
    pub(crate) fn remove(&mut self, prefix: &Ipv4Network) {
        self.table.remove(prefix);
    }

    /// Returns the best route for this prefix, or None if no route exists.
    pub(crate) fn best_for_prefix(&self, prefix: &Ipv4Network) -> Option<&Route> {
        self.table.get(prefix)
    }

    /// Iterate over all (prefix, route) pairs in the Loc-RIB.
    pub(crate) fn all_routes(&self) -> impl Iterator<Item = (&Ipv4Network, &Route)> + '_ {
        self.table.iter()
    }

    /// Remove all routes from the Loc-RIB.
    /// Used by soft-reconfig to wipe the table before replaying routes through new policy.
    pub(crate) fn clear(&mut self) {
        self.table.clear();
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

    fn prefix_10_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap()
    }

    fn prefix_192_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(192, 168, 0, 0), 24).unwrap()
    }

    fn make_route(prefix: Ipv4Network) -> Route {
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
    fn insert_best_returns_route_for_prefix() {
        let mut rib = LocRib::new();
        let prefix = prefix_10_24();
        rib.insert_best(prefix, make_route(prefix));
        assert!(rib.best_for_prefix(&prefix).is_some());
    }

    #[test]
    fn insert_best_replaces_existing() {
        let mut rib = LocRib::new();
        let prefix = prefix_10_24();
        rib.insert_best(prefix, make_route(prefix));
        // Insert again — should replace
        rib.insert_best(prefix, make_route(prefix));
        // Still only one route
        assert_eq!(rib.table.len(), 1);
    }

    #[test]
    fn remove_clears_prefix() {
        let mut rib = LocRib::new();
        let prefix = prefix_10_24();
        rib.insert_best(prefix, make_route(prefix));
        rib.remove(&prefix);
        assert!(rib.best_for_prefix(&prefix).is_none());
    }

    #[test]
    fn all_routes_returns_all_prefixes() {
        let mut rib = LocRib::new();
        let p1 = prefix_10_24();
        let p2 = prefix_192_24();
        rib.insert_best(p1, make_route(p1));
        rib.insert_best(p2, make_route(p2));
        let all: Vec<_> = rib.all_routes().collect();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn best_for_prefix_returns_none_when_absent() {
        let rib = LocRib::new();
        let prefix = prefix_10_24();
        assert!(rib.best_for_prefix(&prefix).is_none());
    }
}
