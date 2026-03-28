pub mod prefix_list;
pub mod route_map;

use crate::config::types::{PrefixListEntry, PrefixListEntryV6, RouteMapEntry, RouterConfig};
use crate::policy::route_map::{evaluate_route_map, evaluate_route_map_v6};
use crate::rib::types::{Route, RouteV6};
use std::collections::HashMap;

/// Indexed policy structures for O(1) lookup during route processing.
pub(crate) struct PolicyDb {
    pub prefix_lists: HashMap<String, Vec<PrefixListEntry>>,
    pub prefix_lists_v6: HashMap<String, Vec<PrefixListEntryV6>>,
    pub route_maps: HashMap<String, Vec<RouteMapEntry>>,
}

impl PolicyDb {
    pub(crate) fn from_config(config: &RouterConfig) -> Self {
        let prefix_lists = config
            .prefix_lists
            .iter()
            .map(|pl| (pl.name.clone(), pl.entries.clone()))
            .collect();
        let prefix_lists_v6 = config
            .prefix_lists_v6
            .iter()
            .map(|pl| (pl.name.clone(), pl.entries.clone()))
            .collect();
        let route_maps = config
            .route_maps
            .iter()
            .map(|rm| (rm.name.clone(), rm.entries.clone()))
            .collect();
        Self {
            prefix_lists,
            prefix_lists_v6,
            route_maps,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn empty() -> Self {
        Self {
            prefix_lists: HashMap::new(),
            prefix_lists_v6: HashMap::new(),
            route_maps: HashMap::new(),
        }
    }
}

/// Per-peer policy configuration needed by apply_inbound / apply_outbound.
#[derive(Debug, Clone)]
pub(crate) struct PeerPolicyConfig {
    pub inbound_route_map: Option<String>,
    pub outbound_route_map: Option<String>,
    pub is_ebgp: bool,
}

/// Apply inbound policy to a received route.
/// RFC 8212: eBGP routes require explicit inbound policy — reject if none configured.
/// iBGP routes with no policy configured pass through.
/// Returns None if the route is rejected; Some(modified_route) if permitted.
pub(crate) fn apply_inbound(
    route: &Route,
    peer_policy: &PeerPolicyConfig,
    policy_db: &PolicyDb,
) -> Option<Route> {
    if peer_policy.is_ebgp && peer_policy.inbound_route_map.is_none() {
        return None; // RFC 8212: no inbound policy on eBGP peer → reject
    }
    match &peer_policy.inbound_route_map {
        None => Some(route.clone()), // iBGP with no policy → pass through
        Some(map_name) => {
            match policy_db.route_maps.get(map_name) {
                Some(entries) => evaluate_route_map(entries, &policy_db.prefix_lists, route),
                None => None, // named map not found → implicit deny (misconfiguration)
            }
        }
    }
}

/// Apply outbound policy before advertising a route to a peer.
/// RFC 8212: eBGP outbound requires explicit policy — reject if none configured.
/// iBGP outbound with no policy configured passes through.
pub(crate) fn apply_outbound(
    route: &Route,
    peer_policy: &PeerPolicyConfig,
    policy_db: &PolicyDb,
) -> Option<Route> {
    if peer_policy.is_ebgp && peer_policy.outbound_route_map.is_none() {
        return None; // RFC 8212: no outbound policy on eBGP peer → reject
    }
    match &peer_policy.outbound_route_map {
        None => Some(route.clone()),
        Some(map_name) => match policy_db.route_maps.get(map_name) {
            Some(entries) => evaluate_route_map(entries, &policy_db.prefix_lists, route),
            None => None,
        },
    }
}

/// Apply inbound policy to a received IPv6 route.
/// RFC 8212: eBGP V6 routes require explicit inbound policy — reject if none configured.
/// iBGP V6 routes with no policy configured pass through.
/// Returns None if the route is rejected; Some(modified_route) if permitted.
pub(crate) fn apply_inbound_v6(
    route: &RouteV6,
    peer_policy: &PeerPolicyConfig,
    policy_db: &PolicyDb,
) -> Option<RouteV6> {
    if peer_policy.is_ebgp && peer_policy.inbound_route_map.is_none() {
        return None; // RFC 8212: no inbound policy on eBGP peer → reject
    }
    match &peer_policy.inbound_route_map {
        None => Some(route.clone()), // iBGP with no policy → pass through
        Some(map_name) => {
            match policy_db.route_maps.get(map_name) {
                Some(entries) => evaluate_route_map_v6(entries, &policy_db.prefix_lists_v6, route),
                None => None, // named map not found → implicit deny (misconfiguration)
            }
        }
    }
}

/// Apply outbound policy before advertising an IPv6 route to a peer.
/// RFC 8212: eBGP V6 outbound requires explicit policy — reject if none configured.
/// iBGP V6 outbound with no policy configured passes through.
pub(crate) fn apply_outbound_v6(
    route: &RouteV6,
    peer_policy: &PeerPolicyConfig,
    policy_db: &PolicyDb,
) -> Option<RouteV6> {
    if peer_policy.is_ebgp && peer_policy.outbound_route_map.is_none() {
        return None; // RFC 8212: no outbound policy on eBGP peer → reject
    }
    match &peer_policy.outbound_route_map {
        None => Some(route.clone()),
        Some(map_name) => match policy_db.route_maps.get(map_name) {
            Some(entries) => evaluate_route_map_v6(entries, &policy_db.prefix_lists_v6, route),
            None => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::types::{PolicyAction, RouteMapEntry, RouterConfig};
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;

    fn make_peer_info() -> PeerInfo {
        PeerInfo {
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
        }
    }

    fn make_ebgp_route() -> Route {
        Route {
            prefix: "10.0.0.0/24".parse().unwrap(),
            attributes: vec![],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_ibgp_route() -> Route {
        Route {
            prefix: "10.0.0.0/24".parse().unwrap(),
            attributes: vec![],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: std::net::Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn permit_all_map() -> Vec<RouteMapEntry> {
        vec![RouteMapEntry {
            seq: 10,
            action: PolicyAction::Permit,
            match_clauses: vec![],
            set_actions: vec![],
        }]
    }

    fn deny_all_map() -> Vec<RouteMapEntry> {
        vec![RouteMapEntry {
            seq: 10,
            action: PolicyAction::Deny,
            match_clauses: vec![],
            set_actions: vec![],
        }]
    }

    // ── RFC 8212 apply_inbound tests ─────────────────────────────────────────

    // Test: apply_inbound, eBGP route, no inbound policy → returns None
    #[test]
    fn apply_inbound_ebgp_no_policy_rejected() {
        let route = make_ebgp_route();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: true,
        };
        assert!(apply_inbound(&route, &peer_policy, &PolicyDb::empty()).is_none());
    }

    // Test: apply_inbound, iBGP route, no inbound policy → returns Some(route) (pass-through)
    #[test]
    fn apply_inbound_ibgp_no_policy_passes_through() {
        let route = make_ibgp_route();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: false,
        };
        assert!(apply_inbound(&route, &peer_policy, &PolicyDb::empty()).is_some());
    }

    // Test: apply_inbound, eBGP route, inbound route map with permit all → returns Some(route)
    #[test]
    fn apply_inbound_ebgp_with_permit_all_passes() {
        let route = make_ebgp_route();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: Some("PERMIT-ALL".to_string()),
            outbound_route_map: None,
            is_ebgp: true,
        };
        let mut policy_db = PolicyDb::empty();
        policy_db
            .route_maps
            .insert("PERMIT-ALL".to_string(), permit_all_map());
        assert!(apply_inbound(&route, &peer_policy, &policy_db).is_some());
    }

    // ── RFC 8212 apply_outbound tests ────────────────────────────────────────

    // Test: apply_outbound, eBGP peer, no outbound policy → returns None
    #[test]
    fn apply_outbound_ebgp_no_policy_rejected() {
        let route = make_ebgp_route();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: true,
        };
        assert!(apply_outbound(&route, &peer_policy, &PolicyDb::empty()).is_none());
    }

    // Test: apply_outbound, iBGP peer, no outbound policy → returns Some(route)
    #[test]
    fn apply_outbound_ibgp_no_policy_passes_through() {
        let route = make_ibgp_route();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: false,
        };
        assert!(apply_outbound(&route, &peer_policy, &PolicyDb::empty()).is_some());
    }

    // Test: apply_outbound, eBGP peer, outbound route map with deny all → returns None
    #[test]
    fn apply_outbound_ebgp_with_deny_all_rejected() {
        let route = make_ebgp_route();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: Some("DENY-ALL".to_string()),
            is_ebgp: true,
        };
        let mut policy_db = PolicyDb::empty();
        policy_db
            .route_maps
            .insert("DENY-ALL".to_string(), deny_all_map());
        assert!(apply_outbound(&route, &peer_policy, &policy_db).is_none());
    }

    // ── PolicyDb tests ────────────────────────────────────────────────────────

    // Test: PolicyDb::from_config indexes prefix_lists by name (HashMap lookup by name works)
    #[test]
    fn policy_db_from_config_indexes_prefix_lists() {
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![crate::config::types::PrefixList {
                name: "MY-LIST".to_string(),
                entries: vec![],
            }],
            prefix_lists_v6: vec![],
            route_maps: vec![],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        };
        let db = PolicyDb::from_config(&config);
        assert!(db.prefix_lists.contains_key("MY-LIST"));
    }

    // Test: PolicyDb::from_config indexes route_maps by name
    #[test]
    fn policy_db_from_config_indexes_route_maps() {
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![crate::config::types::RouteMap {
                name: "MY-MAP".to_string(),
                entries: vec![],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        };
        let db = PolicyDb::from_config(&config);
        assert!(db.route_maps.contains_key("MY-MAP"));
    }

    // Test: PolicyDb::from_config indexes prefix_lists_v6 by name
    #[test]
    fn policy_db_from_config_indexes_prefix_lists_v6() {
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![],
            prefix_lists_v6: vec![crate::config::types::PrefixListV6 {
                name: "V6-LIST".to_string(),
                entries: vec![],
            }],
            route_maps: vec![],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        };
        let db = PolicyDb::from_config(&config);
        assert!(db.prefix_lists_v6.contains_key("V6-LIST"));
    }

    // ── apply_inbound_v6 / apply_outbound_v6 tests ──────────────────────────

    fn make_ebgp_route_v6() -> RouteV6 {
        use crate::rib::types::{PeerInfo, RouteSource};
        use std::net::{Ipv4Addr, SocketAddr};
        use std::str::FromStr;
        use std::time::Instant;
        RouteV6 {
            prefix: "2001:db8::/32".parse().unwrap(),
            attributes: vec![],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: PeerInfo {
                peer_addr: SocketAddr::from_str("10.0.0.1:179").unwrap(),
                bgp_id: Ipv4Addr::new(10, 0, 0, 1),
                remote_as: 65001,
                peer_is_4byte: true,
                peer_supports_route_refresh: false,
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

    fn make_ibgp_route_v6() -> RouteV6 {
        use crate::rib::types::{PeerInfo, RouteSource};
        use std::net::{Ipv4Addr, SocketAddr};
        use std::str::FromStr;
        use std::time::Instant;
        RouteV6 {
            prefix: "2001:db8::/32".parse().unwrap(),
            attributes: vec![],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: PeerInfo {
                peer_addr: SocketAddr::from_str("10.0.0.2:179").unwrap(),
                bgp_id: Ipv4Addr::new(10, 0, 0, 2),
                remote_as: 65000,
                peer_is_4byte: true,
                peer_supports_route_refresh: false,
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

    // Test: apply_inbound_v6 eBGP no policy → returns None (RFC 8212)
    #[test]
    fn apply_inbound_v6_ebgp_no_policy_rejected() {
        let route = make_ebgp_route_v6();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: true,
        };
        assert!(apply_inbound_v6(&route, &peer_policy, &PolicyDb::empty()).is_none());
    }

    // Test: apply_inbound_v6 iBGP no policy → returns Some(route) (pass-through)
    #[test]
    fn apply_inbound_v6_ibgp_no_policy_passes_through() {
        let route = make_ibgp_route_v6();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: false,
        };
        assert!(apply_inbound_v6(&route, &peer_policy, &PolicyDb::empty()).is_some());
    }

    // Test: apply_outbound_v6 eBGP no policy → returns None (RFC 8212)
    #[test]
    fn apply_outbound_v6_ebgp_no_policy_rejected() {
        let route = make_ebgp_route_v6();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: true,
        };
        assert!(apply_outbound_v6(&route, &peer_policy, &PolicyDb::empty()).is_none());
    }

    // Test: apply_inbound_v6 eBGP with permit-all route map → returns Some(route)
    #[test]
    fn apply_inbound_v6_ebgp_with_permit_all_passes() {
        let route = make_ebgp_route_v6();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: Some("PERMIT-ALL".to_string()),
            outbound_route_map: None,
            is_ebgp: true,
        };
        let mut policy_db = PolicyDb::empty();
        policy_db
            .route_maps
            .insert("PERMIT-ALL".to_string(), permit_all_map());
        assert!(apply_inbound_v6(&route, &peer_policy, &policy_db).is_some());
    }

    // Test: apply_outbound_v6 iBGP no policy → returns Some(route) (pass-through)
    #[test]
    fn apply_outbound_v6_ibgp_no_policy_passes_through() {
        let route = make_ibgp_route_v6();
        let peer_policy = PeerPolicyConfig {
            inbound_route_map: None,
            outbound_route_map: None,
            is_ebgp: false,
        };
        assert!(apply_outbound_v6(&route, &peer_policy, &PolicyDb::empty()).is_some());
    }
}
