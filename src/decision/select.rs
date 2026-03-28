use crate::bgp::attributes::PathAttribute;
use crate::rib::types::{Route, RouteV6};
use std::cmp::Ordering;

/// RFC 4271 §9.1.2 — full 9-step BGP path selection.
/// Returns Ordering::Greater if `a` is preferred over `b`.
pub(crate) fn compare_routes(a: &Route, b: &Route, always_compare_med: bool) -> Ordering {
    step_local_pref(a, b)
        .or_else(|| step_as_path_length(a, b))
        .or_else(|| step_origin(a, b))
        .or_else(|| step_med(a, b, always_compare_med))
        .or_else(|| step_ebgp_over_ibgp(a, b))
        // Step 6: IGP metric stub — always None (all metrics equal in Phase 2)
        // Step 6.5: RFC 6811 §5 — RPKI validity tiebreaker (Valid > NotFound > Invalid)
        .or_else(|| step_rpki_validity(a, b))
        .or_else(|| step_oldest_route(a, b))
        .or_else(|| step_bgp_id(a, b))
        .or_else(|| step_peer_ip(a, b))
        .unwrap_or(Ordering::Equal)
}

pub(crate) fn select_best(routes: &[Route], always_compare_med: bool) -> Option<&Route> {
    routes
        .iter()
        .max_by(|a, b| compare_routes(a, b, always_compare_med))
}

/// RFC 4271 section 9.1.2 -- 9-step BGP path selection for IPv6 routes.
/// Identical logic to compare_routes but operates on RouteV6.
pub(crate) fn compare_routes_v6(a: &RouteV6, b: &RouteV6, always_compare_med: bool) -> Ordering {
    step_local_pref_v6(a, b)
        .or_else(|| step_as_path_length_v6(a, b))
        .or_else(|| step_origin_v6(a, b))
        .or_else(|| step_med_v6(a, b, always_compare_med))
        .or_else(|| step_ebgp_over_ibgp_v6(a, b))
        // Step 6: IGP metric stub — always None (all metrics equal)
        // Step 6.5: RFC 6811 §5 — RPKI validity tiebreaker (Valid > NotFound > Invalid)
        .or_else(|| step_rpki_validity_v6(a, b))
        .or_else(|| step_oldest_route_v6(a, b))
        .or_else(|| step_bgp_id_v6(a, b))
        .or_else(|| step_peer_ip_v6(a, b))
        .unwrap_or(Ordering::Equal)
}

pub(crate) fn select_best_v6(routes: &[RouteV6], always_compare_med: bool) -> Option<&RouteV6> {
    routes
        .iter()
        .max_by(|a, b| compare_routes_v6(a, b, always_compare_med))
}

fn step_local_pref(a: &Route, b: &Route) -> Option<Ordering> {
    let la = a.local_pref();
    let lb = b.local_pref();
    if la != lb {
        Some(la.cmp(&lb))
    } else {
        None
    }
}

fn step_as_path_length(a: &Route, b: &Route) -> Option<Ordering> {
    let la = a.as_path().map(|p| p.as_path_length()).unwrap_or(0);
    let lb = b.as_path().map(|p| p.as_path_length()).unwrap_or(0);
    if la != lb {
        Some(lb.cmp(&la))
    } else {
        None
    } // shorter wins → reverse comparison
}

fn step_origin(a: &Route, b: &Route) -> Option<Ordering> {
    match (a.origin(), b.origin()) {
        (Some(oa), Some(ob)) if oa != ob => Some(ob.cmp(&oa)), // lower value wins → reverse
        _ => None,
    }
}

fn step_med(a: &Route, b: &Route, always_compare_med: bool) -> Option<Ordering> {
    let should_compare = if always_compare_med {
        true
    } else {
        // Only compare MED when both routes are from the same neighboring AS
        matches!(
            (a.neighboring_as(), b.neighboring_as()),
            (Some(as_a), Some(as_b)) if as_a == as_b
        )
    };
    if !should_compare {
        return None;
    }
    let ma = a.med().unwrap_or(0);
    let mb = b.med().unwrap_or(0);
    if ma != mb {
        Some(mb.cmp(&ma))
    } else {
        None
    } // lower MED wins → reverse
}

fn step_ebgp_over_ibgp(a: &Route, b: &Route) -> Option<Ordering> {
    match (a.source.is_ebgp(), b.source.is_ebgp()) {
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        _ => None,
    }
}

fn step_oldest_route(a: &Route, b: &Route) -> Option<Ordering> {
    // Older (earlier received_at) wins → reverse comparison
    if a.received_at != b.received_at {
        Some(b.received_at.cmp(&a.received_at))
    } else {
        None
    }
}

fn step_bgp_id(a: &Route, b: &Route) -> Option<Ordering> {
    let id_a = effective_bgp_id(a);
    let id_b = effective_bgp_id(b);
    if id_a != id_b {
        Some(id_b.cmp(&id_a))
    } else {
        None
    } // lower wins → reverse
}

/// RFC 4456 §8: use ORIGINATOR_ID when present, else peer BGP ID.
fn effective_bgp_id(route: &Route) -> u32 {
    for attr in &route.attributes {
        if let PathAttribute::OriginatorId(id) = attr {
            return u32::from_be_bytes(id.octets());
        }
    }
    u32::from_be_bytes(route.peer_info.bgp_id.octets())
}

fn step_peer_ip(a: &Route, b: &Route) -> Option<Ordering> {
    let ip_a = a.peer_info.peer_addr.ip();
    let ip_b = b.peer_info.peer_addr.ip();
    if ip_a != ip_b {
        Some(ip_b.cmp(&ip_a))
    } else {
        None
    } // lower wins → reverse
}

/// RFC 6811 §5 — RPKI validity tiebreaker: Valid(2) > NotFound(1) > Invalid(0).
fn step_rpki_validity(a: &Route, b: &Route) -> Option<Ordering> {
    let pa = a.rpki_validity.preference();
    let pb = b.rpki_validity.preference();
    if pa != pb {
        Some(pa.cmp(&pb))
    } else {
        None
    }
}

// ── IPv6 step functions ───────────────────────────────────────────────────────

fn step_local_pref_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    let la = a.local_pref();
    let lb = b.local_pref();
    if la != lb {
        Some(la.cmp(&lb))
    } else {
        None
    }
}

fn step_as_path_length_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    let la = a.as_path().map(|p| p.as_path_length()).unwrap_or(0);
    let lb = b.as_path().map(|p| p.as_path_length()).unwrap_or(0);
    if la != lb {
        Some(lb.cmp(&la))
    } else {
        None
    } // shorter wins → reverse
}

fn step_origin_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    match (a.origin(), b.origin()) {
        (Some(oa), Some(ob)) if oa != ob => Some(ob.cmp(&oa)), // lower value wins → reverse
        _ => None,
    }
}

fn step_med_v6(a: &RouteV6, b: &RouteV6, always_compare_med: bool) -> Option<Ordering> {
    let should_compare = if always_compare_med {
        true
    } else {
        matches!(
            (a.neighboring_as(), b.neighboring_as()),
            (Some(as_a), Some(as_b)) if as_a == as_b
        )
    };
    if !should_compare {
        return None;
    }
    let ma = a.med().unwrap_or(0);
    let mb = b.med().unwrap_or(0);
    if ma != mb {
        Some(mb.cmp(&ma))
    } else {
        None
    } // lower MED wins → reverse
}

fn step_ebgp_over_ibgp_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    match (a.source.is_ebgp(), b.source.is_ebgp()) {
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        _ => None,
    }
}

fn step_oldest_route_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    if a.received_at != b.received_at {
        Some(b.received_at.cmp(&a.received_at))
    } else {
        None
    }
}

fn step_bgp_id_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    let id_a = effective_bgp_id_v6(a);
    let id_b = effective_bgp_id_v6(b);
    if id_a != id_b {
        Some(id_b.cmp(&id_a))
    } else {
        None
    } // lower wins → reverse
}

/// RFC 4456 §8: use ORIGINATOR_ID when present, else peer BGP ID.
fn effective_bgp_id_v6(route: &RouteV6) -> u32 {
    for attr in &route.attributes {
        if let PathAttribute::OriginatorId(id) = attr {
            return u32::from_be_bytes(id.octets());
        }
    }
    u32::from_be_bytes(route.peer_info.bgp_id.octets())
}

fn step_peer_ip_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    let ip_a = a.peer_info.peer_addr.ip();
    let ip_b = b.peer_info.peer_addr.ip();
    if ip_a != ip_b {
        Some(ip_b.cmp(&ip_a))
    } else {
        None
    } // lower wins → reverse
}

/// RFC 6811 §5 — RPKI validity tiebreaker for IPv6 routes.
fn step_rpki_validity_v6(a: &RouteV6, b: &RouteV6) -> Option<Ordering> {
    let pa = a.rpki_validity.preference();
    let pb = b.rpki_validity.preference();
    if pa != pb {
        Some(pa.cmp(&pb))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, Origin, PathAttribute};
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::time::{Duration, Instant};

    fn make_prefix() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap()
    }

    fn make_peer_info(bgp_id: Ipv4Addr, peer_ip: Ipv4Addr) -> PeerInfo {
        PeerInfo {
            peer_addr: SocketAddr::new(std::net::IpAddr::V4(peer_ip), 179),
            bgp_id,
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

    fn make_ibgp_route(
        attrs: Vec<PathAttribute>,
        bgp_id: Ipv4Addr,
        peer_ip: Ipv4Addr,
        received_at: Instant,
    ) -> Route {
        Route {
            prefix: make_prefix(),
            attributes: attrs,
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info(bgp_id, peer_ip),
            received_at,
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_ebgp_route(
        attrs: Vec<PathAttribute>,
        remote_as: u32,
        bgp_id: Ipv4Addr,
        peer_ip: Ipv4Addr,
        received_at: Instant,
    ) -> Route {
        Route {
            prefix: make_prefix(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as },
            peer_info: make_peer_info(bgp_id, peer_ip),
            received_at,
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn default_bgp_id() -> Ipv4Addr {
        Ipv4Addr::new(10, 0, 0, 1)
    }
    fn default_peer_ip() -> Ipv4Addr {
        Ipv4Addr::new(10, 0, 0, 1)
    }
    fn now() -> Instant {
        Instant::now()
    }

    // ========== Step 1: LOCAL_PREF ==========

    #[test]
    fn step1_higher_local_pref_wins() {
        // route_a has LOCAL_PREF 200 (iBGP), route_b has LOCAL_PREF 100 (iBGP) → a wins
        let t = now();
        let a = make_ibgp_route(
            vec![PathAttribute::LocalPref(200)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![PathAttribute::LocalPref(100)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step1_ebgp_treated_as_100_falls_through() {
        // eBGP route with LOCAL_PREF attr 50 → treated as 100; iBGP with LOCAL_PREF 100 → 100;
        // equal local_pref, so falls through to step 2; result not Greater at step 1.
        // Both routes have the same AS_PATH length (0), same origin (none), etc.
        // They should compare as Equal overall (all else equal).
        let t = now();
        let a = make_ebgp_route(
            vec![PathAttribute::LocalPref(50)],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![PathAttribute::LocalPref(100)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        // local_pref(a)=100, local_pref(b)=100 → equal, not Greater at this step
        // Full compare falls through to step 5 where eBGP beats iBGP
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    // ========== Step 2: AS_PATH length ==========

    #[test]
    fn step2_shorter_as_path_wins() {
        // route_a has AS_PATH [65001] (length 1), route_b [65001, 65002] (length 2) → a wins
        let t = now();
        let a = make_ibgp_route(
            vec![
                PathAttribute::LocalPref(100),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            ],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![
                PathAttribute::LocalPref(100),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001, 65002])])),
            ],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step2_as_set_counts_as_1() {
        // AS_SET{65001,65002} vs AS_SET{65001} → both sets count as 1, equal
        let t = now();
        let a = make_ibgp_route(
            vec![PathAttribute::AsPath(AsPath(vec![AsPathSegment::Set(
                vec![65001, 65002],
            )]))],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![PathAttribute::AsPath(AsPath(vec![AsPathSegment::Set(
                vec![65001],
            )]))],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        // Both have length 1, so step 2 is equal
        assert_eq!(compare_routes(&a, &b, false), Ordering::Equal);
    }

    #[test]
    fn step2_mixed_sequence_and_set_length() {
        // AS_PATH [Sequence{65001}, Set{65001,65002}] → length 2 (1 + 1)
        let path = AsPath(vec![
            AsPathSegment::Sequence(vec![65001]),
            AsPathSegment::Set(vec![65001, 65002]),
        ]);
        assert_eq!(path.as_path_length(), 2);
    }

    // ========== Step 3: ORIGIN ==========

    #[test]
    fn step3_igp_beats_egp() {
        let t = now();
        let a = make_ibgp_route(
            vec![PathAttribute::Origin(Origin::Igp)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![PathAttribute::Origin(Origin::Egp)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step3_egp_beats_incomplete() {
        let t = now();
        let a = make_ibgp_route(
            vec![PathAttribute::Origin(Origin::Egp)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![PathAttribute::Origin(Origin::Incomplete)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    // ========== Step 4: MED (same AS only) ==========

    #[test]
    fn step4_lower_med_wins_same_as() {
        // route_a MED=50 from AS 65001, route_b MED=100 from AS 65001 → a wins
        let t = now();
        let a = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::Med(50),
            ],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::Med(100),
            ],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step4_med_skipped_different_as() {
        // route_a MED=50 from AS 65001, route_b MED=10 from AS 65002 → step skipped
        // Falls through to step 5: both eBGP → equal at step 5
        // Then steps 7-9: both same bgp_id and peer_ip → Equal overall
        let t = now();
        let a = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::Med(50),
            ],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65002])])),
                PathAttribute::Med(10),
            ],
            65002,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        // MED step skipped (different ASes), all remaining steps equal → Equal
        assert_eq!(compare_routes(&a, &b, false), Ordering::Equal);
    }

    #[test]
    fn step4_missing_med_treated_as_zero() {
        // route_a no MED, route_b MED=100 (same AS) → no-MED treated as 0 → a wins
        let t = now();
        let a = make_ebgp_route(
            vec![PathAttribute::AsPath(AsPath(vec![
                AsPathSegment::Sequence(vec![65001]),
            ]))],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::Med(100),
            ],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    // ========== Step 5: eBGP over iBGP ==========

    #[test]
    fn step5_ebgp_beats_ibgp() {
        let t = now();
        let a = make_ebgp_route(vec![], 65001, default_bgp_id(), default_peer_ip(), t);
        let b = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    // ========== Steps 7-9: Tiebreakers ==========

    #[test]
    fn step7_older_route_wins() {
        // route_a received earlier → wins
        let earlier = Instant::now();
        let later = earlier + Duration::from_secs(1);
        let a = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), earlier);
        let b = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), later);
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step8_lower_bgp_id_wins() {
        // equal received_at: route_a bgp_id 10.0.0.1, route_b bgp_id 10.0.0.2 → a wins
        let t = now();
        let a = make_ibgp_route(vec![], Ipv4Addr::new(10, 0, 0, 1), default_peer_ip(), t);
        let b = make_ibgp_route(vec![], Ipv4Addr::new(10, 0, 0, 2), default_peer_ip(), t);
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step9_lower_peer_ip_wins() {
        // equal bgp_id: route_a peer_ip 10.0.0.1, route_b peer_ip 10.0.0.2 → a wins
        let t = now();
        let a = make_ibgp_route(vec![], default_bgp_id(), Ipv4Addr::new(10, 0, 0, 1), t);
        let b = make_ibgp_route(vec![], default_bgp_id(), Ipv4Addr::new(10, 0, 0, 2), t);
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    // ========== Step 8: BGP ID / ORIGINATOR_ID tiebreaker ==========

    #[test]
    fn step8_originator_id_used_when_present() {
        let t = now();
        // route_a has OriginatorId 10.0.0.3 (low), bgp_id 10.0.0.9 (high)
        // route_b has no OriginatorId, bgp_id 10.0.0.5
        // effective: a=10.0.0.3 wins over b=10.0.0.5 (lower wins)
        let a = make_ibgp_route(
            vec![PathAttribute::OriginatorId(Ipv4Addr::new(10, 0, 0, 3))],
            Ipv4Addr::new(10, 0, 0, 9),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(vec![], Ipv4Addr::new(10, 0, 0, 5), default_peer_ip(), t);
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn step8_bgp_id_used_when_no_originator_id() {
        let t = now();
        let a = make_ibgp_route(vec![], Ipv4Addr::new(10, 0, 0, 1), default_peer_ip(), t);
        let b = make_ibgp_route(vec![], Ipv4Addr::new(10, 0, 0, 2), default_peer_ip(), t);
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }

    #[test]
    fn always_compare_med_lower_med_wins_across_different_as() {
        let t = now();
        let a = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::Med(50),
            ],
            65001,
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ebgp_route(
            vec![
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65002])])),
                PathAttribute::Med(100),
            ],
            65002,
            Ipv4Addr::new(10, 0, 0, 2),
            Ipv4Addr::new(10, 0, 0, 2),
            t,
        );
        // With always_compare_med=true, MED 50 < 100 so a wins
        assert_eq!(compare_routes(&a, &b, true), Ordering::Greater);
        // With always_compare_med=false, MED step skipped (different AS)
        // Falls through to tiebreakers — b has lower bgp_id/peer_ip so compare result differs
    }

    // ========== select_best ==========

    #[test]
    fn select_best_empty_returns_none() {
        let routes: Vec<Route> = vec![];
        assert!(select_best(&routes, false).is_none());
    }

    #[test]
    fn select_best_single_route() {
        let t = now();
        let r = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        let routes = vec![r.clone()];
        let best = select_best(&routes, false);
        assert!(best.is_some());
        assert_eq!(best.unwrap().prefix, r.prefix);
    }

    #[test]
    fn select_best_three_routes_picks_highest_local_pref() {
        let t = now();
        let a = make_ibgp_route(
            vec![PathAttribute::LocalPref(200)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route(
            vec![PathAttribute::LocalPref(100)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let c = make_ibgp_route(
            vec![PathAttribute::LocalPref(150)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let routes = vec![a.clone(), b, c];
        let best = select_best(&routes, false).unwrap();
        // Best should be route with LOCAL_PREF 200
        let lp = best.local_pref();
        assert_eq!(lp, 200);
    }

    #[test]
    fn select_best_equal_routes_returns_deterministic() {
        // Two routes equal across all steps → should return one (deterministically)
        let t = now();
        let a = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        let b = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        let routes = vec![a, b];
        // Must return Some (not None or panic)
        assert!(select_best(&routes, false).is_some());
    }

    // ========== select_best_v6 ==========

    use crate::rib::types::RouteV6;
    use ipnetwork::Ipv6Network;
    use std::net::Ipv6Addr;

    fn make_v6_prefix() -> Ipv6Network {
        Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap()
    }

    fn make_ibgp_route_v6(
        attrs: Vec<PathAttribute>,
        bgp_id: Ipv4Addr,
        peer_ip: Ipv4Addr,
        received_at: Instant,
    ) -> RouteV6 {
        use crate::rib::types::RouteSource;
        RouteV6 {
            prefix: make_v6_prefix(),
            attributes: attrs,
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info(bgp_id, peer_ip),
            received_at,
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_ebgp_route_v6(
        attrs: Vec<PathAttribute>,
        remote_as: u32,
        bgp_id: Ipv4Addr,
        peer_ip: Ipv4Addr,
        received_at: Instant,
    ) -> RouteV6 {
        use crate::rib::types::RouteSource;
        RouteV6 {
            prefix: make_v6_prefix(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as },
            peer_info: make_peer_info(bgp_id, peer_ip),
            received_at,
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn select_best_v6_empty_returns_none() {
        let routes: Vec<RouteV6> = vec![];
        assert!(select_best_v6(&routes, false).is_none());
    }

    #[test]
    fn select_best_v6_higher_local_pref_wins() {
        let t = now();
        let a = make_ibgp_route_v6(
            vec![PathAttribute::LocalPref(200)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route_v6(
            vec![PathAttribute::LocalPref(100)],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let routes = vec![a, b];
        let best = select_best_v6(&routes, false).unwrap();
        assert_eq!(best.local_pref(), 200);
    }

    #[test]
    fn select_best_v6_shorter_as_path_wins() {
        let t = now();
        let a = make_ibgp_route_v6(
            vec![
                PathAttribute::LocalPref(100),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            ],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let b = make_ibgp_route_v6(
            vec![
                PathAttribute::LocalPref(100),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001, 65002])])),
            ],
            default_bgp_id(),
            default_peer_ip(),
            t,
        );
        let routes = vec![b, a.clone()];
        let best = select_best_v6(&routes, false).unwrap();
        // Best has the shorter AS_PATH (length 1)
        let len = best.as_path().map(|p| p.as_path_length()).unwrap_or(0);
        assert_eq!(len, 1);
    }

    #[test]
    fn select_best_v6_ebgp_beats_ibgp() {
        let t = now();
        let ebgp = make_ebgp_route_v6(vec![], 65001, default_bgp_id(), default_peer_ip(), t);
        let ibgp = make_ibgp_route_v6(vec![], default_bgp_id(), default_peer_ip(), t);
        let routes = vec![ibgp, ebgp];
        let best = select_best_v6(&routes, false).unwrap();
        assert!(best.source.is_ebgp());
    }

    // ========== Step 6.5: RPKI validity tiebreaker ==========

    #[test]
    fn step_rpki_valid_beats_not_found() {
        use crate::rpki::types::ValidationState;
        let t = now();
        let mut valid = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        valid.rpki_validity = ValidationState::Valid;
        let mut not_found = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        not_found.rpki_validity = ValidationState::NotFound;
        assert_eq!(compare_routes(&valid, &not_found, false), Ordering::Greater);
    }

    #[test]
    fn step_rpki_not_found_beats_invalid() {
        use crate::rpki::types::ValidationState;
        let t = now();
        let mut not_found = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        not_found.rpki_validity = ValidationState::NotFound;
        let mut invalid = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        invalid.rpki_validity = ValidationState::Invalid;
        assert_eq!(
            compare_routes(&not_found, &invalid, false),
            Ordering::Greater
        );
    }

    #[test]
    fn step_rpki_valid_beats_invalid() {
        use crate::rpki::types::ValidationState;
        let t = now();
        let mut valid = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        valid.rpki_validity = ValidationState::Valid;
        let mut invalid = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), t);
        invalid.rpki_validity = ValidationState::Invalid;
        assert_eq!(compare_routes(&valid, &invalid, false), Ordering::Greater);
    }

    #[test]
    fn step_rpki_equal_validity_falls_through() {
        use crate::rpki::types::ValidationState;
        // Both NotFound → step 6.5 is None, falls through to older route / tiebreakers
        let earlier = Instant::now();
        let later = earlier + std::time::Duration::from_secs(1);
        let mut a = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), earlier);
        a.rpki_validity = ValidationState::NotFound;
        let mut b = make_ibgp_route(vec![], default_bgp_id(), default_peer_ip(), later);
        b.rpki_validity = ValidationState::NotFound;
        // RPKI equal → falls through to oldest_route → 'a' (earlier) wins
        assert_eq!(compare_routes(&a, &b, false), Ordering::Greater);
    }
}
