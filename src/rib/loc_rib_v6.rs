use crate::rib::types::RouteV6;
use ipnetwork::Ipv6Network;
use std::collections::HashMap;

/// Stores the best-path IPv6 route per prefix (Loc-RIB per RFC 4271 §3.2, IPv6 AFI).
///
/// Exactly one RouteV6 per prefix — the result of the decision process.
pub(crate) struct LocRibV6 {
    table: HashMap<Ipv6Network, RouteV6>,
}

impl Default for LocRibV6 {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl LocRibV6 {
    pub(crate) fn new() -> Self {
        Self {
            table: HashMap::new(),
        }
    }

    /// Insert or replace the best route for this prefix.
    pub(crate) fn insert_best(&mut self, prefix: Ipv6Network, route: RouteV6) {
        self.table.insert(prefix, route);
    }

    /// Remove the best route for this prefix.
    pub(crate) fn remove(&mut self, prefix: &Ipv6Network) {
        self.table.remove(prefix);
    }

    /// Returns the best route for this prefix, or None if no route exists.
    pub(crate) fn best_for_prefix(&self, prefix: &Ipv6Network) -> Option<&RouteV6> {
        self.table.get(prefix)
    }

    /// Iterate over all (prefix, route) pairs in the Loc-RIB.
    pub(crate) fn all_routes(&self) -> impl Iterator<Item = (&Ipv6Network, &RouteV6)> + '_ {
        self.table.iter()
    }

    /// Remove all routes from the Loc-RIB.
    pub(crate) fn clear(&mut self) {
        self.table.clear();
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

    fn prefix_2001_32() -> Ipv6Network {
        Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap()
    }

    fn prefix_fc00_48() -> Ipv6Network {
        Ipv6Network::new(Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 48).unwrap()
    }

    fn make_route(prefix: Ipv6Network) -> RouteV6 {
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
    fn insert_best_returns_route_for_prefix() {
        let mut rib = LocRibV6::new();
        let prefix = prefix_2001_32();
        rib.insert_best(prefix, make_route(prefix));
        assert!(rib.best_for_prefix(&prefix).is_some());
    }

    #[test]
    fn insert_best_replaces_existing() {
        let mut rib = LocRibV6::new();
        let prefix = prefix_2001_32();
        rib.insert_best(prefix, make_route(prefix));
        rib.insert_best(prefix, make_route(prefix));
        assert_eq!(rib.table.len(), 1);
    }

    #[test]
    fn remove_clears_prefix() {
        let mut rib = LocRibV6::new();
        let prefix = prefix_2001_32();
        rib.insert_best(prefix, make_route(prefix));
        rib.remove(&prefix);
        assert!(rib.best_for_prefix(&prefix).is_none());
    }

    #[test]
    fn all_routes_returns_all_prefixes() {
        let mut rib = LocRibV6::new();
        let p1 = prefix_2001_32();
        let p2 = prefix_fc00_48();
        rib.insert_best(p1, make_route(p1));
        rib.insert_best(p2, make_route(p2));
        let all: Vec<_> = rib.all_routes().collect();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn best_for_prefix_returns_none_when_absent() {
        let rib = LocRibV6::new();
        let prefix = prefix_2001_32();
        assert!(rib.best_for_prefix(&prefix).is_none());
    }

    #[test]
    fn clear_empties_table() {
        let mut rib = LocRibV6::new();
        let p1 = prefix_2001_32();
        let p2 = prefix_fc00_48();
        rib.insert_best(p1, make_route(p1));
        rib.insert_best(p2, make_route(p2));
        rib.clear();
        let all: Vec<_> = rib.all_routes().collect();
        assert!(all.is_empty());
    }
}
