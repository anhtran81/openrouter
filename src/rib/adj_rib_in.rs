use crate::rib::types::Route;
use ipnetwork::Ipv4Network;
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};

/// Stores per-peer received routes (Adj-RIB-In per RFC 4271 §3.2).
///
/// Outer key: peer SocketAddr (each peer has its own table).
/// Inner key: (network_address, prefix_length, path_id) — path_id=0 for non-Add-Path peers.
/// RFC 7911: multiple paths from the same Add-Path peer are stored as distinct entries.
pub(crate) struct AdjRibIn {
    tables: HashMap<SocketAddr, HashMap<(Ipv4Addr, u8, u32), Route>>,
}

impl Default for AdjRibIn {
    fn default() -> Self {
        Self::new()
    }
}

impl AdjRibIn {
    pub(crate) fn new() -> Self {
        Self {
            tables: HashMap::new(),
        }
    }

    /// Insert or replace the route for (peer, prefix) using path_id=0.
    /// Used by non-Add-Path peers — behaves identically to the old single-path insert.
    pub(crate) fn insert(&mut self, peer: SocketAddr, prefix: Ipv4Network, route: Route) {
        self.insert_with_path_id(peer, prefix, 0, route);
    }

    /// Insert a route keyed by (peer, prefix, path_id).
    /// For Add-Path peers, different path_ids store independent routes for the same prefix.
    pub(crate) fn insert_with_path_id(
        &mut self,
        peer: SocketAddr,
        prefix: Ipv4Network,
        path_id: u32,
        route: Route,
    ) {
        let peer_table = self.tables.entry(peer).or_default();
        peer_table.insert((prefix.network(), prefix.prefix(), path_id), route);
    }

    /// Remove the route for (peer, prefix) using path_id=0.
    /// Backward-compat wrapper — removes ALL path variants (for non-Add-Path withdrawals).
    pub(crate) fn withdraw(&mut self, peer: SocketAddr, prefix: &Ipv4Network) {
        self.withdraw_all_paths(peer, prefix);
    }

    /// Remove only the specific (prefix, path_id) entry for this peer.
    /// RFC 7911: withdrawal with a path_id removes only that path, not all paths.
    pub(crate) fn withdraw_path(&mut self, peer: SocketAddr, prefix: &Ipv4Network, path_id: u32) {
        if let Some(peer_table) = self.tables.get_mut(&peer) {
            peer_table.remove(&(prefix.network(), prefix.prefix(), path_id));
        }
    }

    /// Remove ALL path variants for (prefix) from this peer.
    /// Used for non-Add-Path peers (where path_id is always 0) and for cleanup.
    pub(crate) fn withdraw_all_paths(&mut self, peer: SocketAddr, prefix: &Ipv4Network) {
        if let Some(peer_table) = self.tables.get_mut(&peer) {
            let net = prefix.network();
            let len = prefix.prefix();
            peer_table
                .retain(|(addr, prefix_len, _path_id), _| !(*addr == net && *prefix_len == len));
        }
    }

    /// Returns all (peer_addr, path_id, &Route) tuples that have a route for this prefix.
    /// For non-Add-Path peers, path_id will be 0.
    pub(crate) fn routes_for_prefix(&self, prefix: &Ipv4Network) -> Vec<(SocketAddr, u32, &Route)> {
        let net = prefix.network();
        let len = prefix.prefix();
        let mut result = Vec::new();
        for (peer, table) in &self.tables {
            for ((addr, prefix_len, path_id), route) in table {
                if *addr == net && *prefix_len == len {
                    result.push((*peer, *path_id, route));
                }
            }
        }
        result
    }

    /// Returns all (prefix, path_id, &Route) tuples stored for this peer.
    pub(crate) fn peer_routes(&self, peer: SocketAddr) -> Vec<(Ipv4Network, u32, &Route)> {
        match self.tables.get(&peer) {
            None => vec![],
            Some(table) => table
                .iter()
                .map(|((addr, len, path_id), route)| {
                    let prefix =
                        Ipv4Network::new(*addr, *len).expect("stored key is always a valid prefix");
                    (prefix, *path_id, route)
                })
                .collect(),
        }
    }

    /// Returns all distinct prefixes stored across all peers.
    /// Used by Add-Path populate logic to iterate all known prefixes.
    pub(crate) fn all_prefixes(&self) -> std::collections::HashSet<Ipv4Network> {
        let mut prefixes = std::collections::HashSet::new();
        for table in self.tables.values() {
            for (addr, len, _path_id) in table.keys() {
                if let Ok(net) = Ipv4Network::new(*addr, *len) {
                    prefixes.insert(net);
                }
            }
        }
        prefixes
    }

    /// Remove all routes for a peer (called on session teardown).
    pub(crate) fn remove_peer(&mut self, peer: SocketAddr) {
        self.tables.remove(&peer);
    }

    /// Mark all routes from this peer as stale (GR helper: peer session dropped).
    pub(crate) fn mark_peer_stale(&mut self, peer: SocketAddr) {
        if let Some(table) = self.tables.get_mut(&peer) {
            for route in table.values_mut() {
                route.is_stale = true;
            }
        }
    }

    /// Clear stale marking on all routes from this peer (EoR received).
    pub(crate) fn clear_peer_stale(&mut self, peer: SocketAddr) {
        if let Some(table) = self.tables.get_mut(&peer) {
            for route in table.values_mut() {
                route.is_stale = false;
            }
        }
    }

    /// Count stale routes for a peer (observability / testing).
    pub(crate) fn stale_count_for_peer(&self, peer: SocketAddr) -> usize {
        self.tables
            .get(&peer)
            .map(|t| t.values().filter(|r| r.is_stale).count())
            .unwrap_or(0)
    }

    /// Returns owned clones of all routes across all peers, for soft-reconfig replay.
    /// Returns Vec<(peer_addr, prefix, route_clone)>.
    pub(crate) fn all_routes_cloned(&self) -> Vec<(SocketAddr, Ipv4Network, Route)> {
        let mut result = Vec::new();
        for (peer, table) in &self.tables {
            for ((addr, len, _path_id), route) in table {
                let prefix =
                    Ipv4Network::new(*addr, *len).expect("stored key is always a valid prefix");
                result.push((*peer, prefix, route.clone()));
            }
        }
        result
    }

    /// Iterate all routes mutably, yielding (prefix, &mut Route) for each entry.
    /// Used by RPKI re-validation to update rpki_validity in place.
    /// Returns the set of prefixes whose rpki_validity changed.
    pub(crate) fn update_rpki_validity<F>(
        &mut self,
        mut update_fn: F,
    ) -> std::collections::HashSet<Ipv4Network>
    where
        F: FnMut(Ipv4Network, &mut Route) -> bool,
    {
        let mut changed = std::collections::HashSet::new();
        for table in self.tables.values_mut() {
            for ((addr, len, _path_id), route) in table.iter_mut() {
                let prefix =
                    Ipv4Network::new(*addr, *len).expect("stored key is always a valid prefix");
                if update_fn(prefix, route) {
                    changed.insert(prefix);
                }
            }
        }
        changed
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

    fn prefix_10_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap()
    }

    fn prefix_192_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(192, 168, 0, 0), 24).unwrap()
    }

    fn make_route(peer: SocketAddr, prefix: Ipv4Network) -> Route {
        Route {
            prefix,
            attributes: vec![],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: PeerInfo {
                peer_addr: peer,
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
    fn insert_single_route_shows_in_routes_for_prefix() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].0, peer_a());
        assert_eq!(routes[0].1, 0); // path_id=0 for non-Add-Path
    }

    #[test]
    fn two_peers_same_prefix_returns_two_routes() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        rib.insert(peer_b(), prefix, make_route(peer_b(), prefix));
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 2);
    }

    #[test]
    fn withdraw_peer_a_leaves_only_peer_b() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        rib.insert(peer_b(), prefix, make_route(peer_b(), prefix));
        rib.withdraw(peer_a(), &prefix);
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].0, peer_b());
    }

    #[test]
    fn withdraw_removes_complete_entry() {
        // After withdrawal, routes_for_prefix for that peer returns empty
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        rib.withdraw(peer_a(), &prefix);
        let routes = rib.routes_for_prefix(&prefix);
        // No peer A route remains
        assert!(routes.iter().all(|(peer, _, _)| *peer != peer_a()));
    }

    #[test]
    fn peer_routes_returns_only_own_routes() {
        let mut rib = AdjRibIn::new();
        let prefix_a = prefix_10_24();
        let prefix_b = prefix_192_24();
        rib.insert(peer_a(), prefix_a, make_route(peer_a(), prefix_a));
        rib.insert(peer_b(), prefix_b, make_route(peer_b(), prefix_b));
        let routes_a = rib.peer_routes(peer_a());
        assert_eq!(routes_a.len(), 1);
        assert_eq!(routes_a[0].0, prefix_a);
        assert_eq!(routes_a[0].1, 0); // path_id=0 for non-Add-Path
    }

    #[test]
    fn insert_or_replace_same_peer_prefix() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        // Insert original
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        // Replace with new route (would have different received_at in practice)
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        // Still only one route for peer A (path_id=0 collision replaces)
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1);
        // And peer_routes also shows exactly one
        let peer_routes = rib.peer_routes(peer_a());
        assert_eq!(peer_routes.len(), 1);
    }

    #[test]
    fn remove_peer_clears_all_its_routes() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        rib.remove_peer(peer_a());
        let routes = rib.peer_routes(peer_a());
        assert!(routes.is_empty());
    }

    #[test]
    fn all_routes_cloned_empty_rib_returns_empty() {
        let rib = AdjRibIn::new();
        let result = rib.all_routes_cloned();
        assert!(result.is_empty());
    }

    #[test]
    fn all_routes_cloned_single_peer_two_routes() {
        let mut rib = AdjRibIn::new();
        let p = peer_a();
        let pfx1 = prefix_10_24();
        let pfx2 = prefix_192_24();
        rib.insert(p, pfx1, make_route(p, pfx1));
        rib.insert(p, pfx2, make_route(p, pfx2));
        let result = rib.all_routes_cloned();
        assert_eq!(result.len(), 2);
        // All entries belong to peer_a
        assert!(result.iter().all(|(peer, _, _)| *peer == p));
    }

    #[test]
    fn all_routes_cloned_two_peers_returns_both() {
        let mut rib = AdjRibIn::new();
        let pfx = prefix_10_24();
        rib.insert(peer_a(), pfx, make_route(peer_a(), pfx));
        rib.insert(peer_b(), pfx, make_route(peer_b(), pfx));
        let result = rib.all_routes_cloned();
        assert_eq!(result.len(), 2);
        // Clones are independent of stored routes
        let (_, _, route_clone) = &result[0];
        let _ = route_clone.prefix; // can access without affecting RIB
    }

    // ── Stale marking tests ──────────────────────────────────────────────────

    #[test]
    fn test_route_is_stale_defaults_false() {
        let pfx = prefix_10_24();
        let route = make_route(peer_a(), pfx);
        assert!(!route.is_stale, "Route.is_stale must default to false");
    }

    #[test]
    fn test_mark_peer_stale() {
        let mut rib = AdjRibIn::new();
        let pfx1 = prefix_10_24();
        let pfx2 = prefix_192_24();
        // Insert 2 routes for peer A, 1 for peer B
        rib.insert(peer_a(), pfx1, make_route(peer_a(), pfx1));
        rib.insert(peer_a(), pfx2, make_route(peer_a(), pfx2));
        rib.insert(peer_b(), pfx1, make_route(peer_b(), pfx1));

        rib.mark_peer_stale(peer_a());

        // Both peer A routes should be stale
        assert_eq!(rib.stale_count_for_peer(peer_a()), 2);
        // peer B route should be unchanged (not stale)
        assert_eq!(rib.stale_count_for_peer(peer_b()), 0);
    }

    #[test]
    fn test_clear_peer_stale() {
        let mut rib = AdjRibIn::new();
        let pfx1 = prefix_10_24();
        let pfx2 = prefix_192_24();
        rib.insert(peer_a(), pfx1, make_route(peer_a(), pfx1));
        rib.insert(peer_a(), pfx2, make_route(peer_a(), pfx2));

        rib.mark_peer_stale(peer_a());
        assert_eq!(rib.stale_count_for_peer(peer_a()), 2);

        rib.clear_peer_stale(peer_a());
        assert_eq!(rib.stale_count_for_peer(peer_a()), 0);
    }

    #[test]
    fn test_mark_peer_stale_nonexistent_peer() {
        let mut rib = AdjRibIn::new();
        // Should not panic on unknown peer
        rib.mark_peer_stale(peer_a());
        assert_eq!(rib.stale_count_for_peer(peer_a()), 0);
    }

    #[test]
    fn test_stale_count_for_peer() {
        let mut rib = AdjRibIn::new();
        let pfx1 = prefix_10_24();
        let pfx2 = prefix_192_24();
        rib.insert(peer_a(), pfx1, make_route(peer_a(), pfx1));
        rib.insert(peer_a(), pfx2, make_route(peer_a(), pfx2));

        assert_eq!(rib.stale_count_for_peer(peer_a()), 0);
        rib.mark_peer_stale(peer_a());
        assert_eq!(rib.stale_count_for_peer(peer_a()), 2);
    }

    // ── Add-Path multi-path tests ─────────────────────────────────────────────

    #[test]
    fn insert_with_path_id_stores_two_paths_for_same_prefix() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert_with_path_id(peer_a(), prefix, 1, make_route(peer_a(), prefix));
        rib.insert_with_path_id(peer_a(), prefix, 2, make_route(peer_a(), prefix));
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(
            routes.len(),
            2,
            "Two distinct paths stored for same prefix with different path_ids"
        );
    }

    #[test]
    fn withdraw_path_removes_only_specific_path_id() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert_with_path_id(peer_a(), prefix, 1, make_route(peer_a(), prefix));
        rib.insert_with_path_id(peer_a(), prefix, 2, make_route(peer_a(), prefix));
        rib.withdraw_path(peer_a(), &prefix, 1);
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1, "Only path_id=1 removed; path_id=2 remains");
        assert_eq!(routes[0].1, 2, "Remaining route has path_id=2");
    }

    #[test]
    fn withdraw_all_paths_removes_all_path_ids_for_prefix() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert_with_path_id(peer_a(), prefix, 1, make_route(peer_a(), prefix));
        rib.insert_with_path_id(peer_a(), prefix, 2, make_route(peer_a(), prefix));
        rib.insert_with_path_id(peer_a(), prefix, 3, make_route(peer_a(), prefix));
        rib.withdraw_all_paths(peer_a(), &prefix);
        let routes = rib.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "All path_ids removed by withdraw_all_paths"
        );
    }

    #[test]
    fn insert_wrapper_uses_path_id_zero() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert(peer_a(), prefix, make_route(peer_a(), prefix));
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].1, 0, "Non-Add-Path insert uses path_id=0");
    }

    #[test]
    fn routes_for_prefix_returns_all_path_id_variants_across_peers() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        // peer_a has two add-path routes
        rib.insert_with_path_id(peer_a(), prefix, 1, make_route(peer_a(), prefix));
        rib.insert_with_path_id(peer_a(), prefix, 2, make_route(peer_a(), prefix));
        // peer_b has one non-add-path route
        rib.insert(peer_b(), prefix, make_route(peer_b(), prefix));
        let routes = rib.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 3, "Two from peer_a + one from peer_b");
    }

    #[test]
    fn peer_routes_returns_path_id_tuples() {
        let mut rib = AdjRibIn::new();
        let prefix = prefix_10_24();
        rib.insert_with_path_id(peer_a(), prefix, 1, make_route(peer_a(), prefix));
        rib.insert_with_path_id(peer_a(), prefix, 2, make_route(peer_a(), prefix));
        let routes = rib.peer_routes(peer_a());
        assert_eq!(routes.len(), 2);
        let path_ids: std::collections::HashSet<u32> =
            routes.iter().map(|(_, pid, _)| *pid).collect();
        assert!(path_ids.contains(&1));
        assert!(path_ids.contains(&2));
    }

    #[test]
    fn withdraw_all_paths_does_not_affect_other_prefixes() {
        let mut rib = AdjRibIn::new();
        let pfx1 = prefix_10_24();
        let pfx2 = prefix_192_24();
        rib.insert_with_path_id(peer_a(), pfx1, 1, make_route(peer_a(), pfx1));
        rib.insert_with_path_id(peer_a(), pfx2, 1, make_route(peer_a(), pfx2));
        rib.withdraw_all_paths(peer_a(), &pfx1);
        assert!(rib.routes_for_prefix(&pfx1).is_empty());
        assert_eq!(rib.routes_for_prefix(&pfx2).len(), 1, "pfx2 unaffected");
    }
}
