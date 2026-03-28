use crate::bgp::attributes::{LargeCommunity, PathAttribute};
use crate::config::types::{
    MatchClause, PolicyAction, PrefixListEntry, PrefixListEntryV6, RouteMapEntry, SetAction,
};
use crate::policy::prefix_list::{evaluate_prefix_list, evaluate_prefix_list_v6};
use crate::rib::types::{Route, RouteV6};
use std::collections::HashMap;

/// Evaluate all match clauses for `entry` against `route`.
/// Returns true if ALL clauses match (AND logic), or entry has no clauses (unconditional match).
fn entry_matches_route(
    entry: &RouteMapEntry,
    prefix_lists: &HashMap<String, Vec<PrefixListEntry>>,
    route: &Route,
) -> bool {
    for clause in &entry.match_clauses {
        let matched = match clause {
            MatchClause::PrefixList { name } => match prefix_lists.get(name) {
                Some(entries) => {
                    evaluate_prefix_list(entries, &route.prefix) == Some(PolicyAction::Permit)
                }
                None => false,
            },
            MatchClause::Community { value } => route
                .attributes
                .iter()
                .any(|attr| matches!(attr, PathAttribute::Community(cvs) if cvs.contains(value))),
            MatchClause::AsPathContains { substring } => {
                match route.as_path() {
                    Some(path) => {
                        // Serialize AS_SEQUENCE segments as space-separated ASNs for substring match
                        let serialized: String = path
                            .0
                            .iter()
                            .filter_map(|seg| match seg {
                                crate::bgp::attributes::AsPathSegment::Sequence(asns) => Some(
                                    asns.iter()
                                        .map(|a| a.to_string())
                                        .collect::<Vec<_>>()
                                        .join(" "),
                                ),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        serialized.contains(substring.as_str())
                    }
                    None => false,
                }
            }
            MatchClause::ExtCommunity {
                type_byte,
                subtype_byte,
            } => route.attributes.iter().any(|attr| {
                if let PathAttribute::ExtCommunity(communities) = attr {
                    communities
                        .iter()
                        .any(|ec| ec[0] == *type_byte && ec[1] == *subtype_byte)
                } else {
                    false
                }
            }),
            MatchClause::LargeCommunity {
                global_admin,
                local_data_1,
                local_data_2,
            } => route.attributes.iter().any(|attr| {
                if let PathAttribute::LargeCommunity(lcs) = attr {
                    lcs.iter().any(|lc| {
                        lc.global_admin == *global_admin
                            && local_data_1.is_none_or(|v| lc.local_data_1 == v)
                            && local_data_2.is_none_or(|v| lc.local_data_2 == v)
                    })
                } else {
                    false
                }
            }),
        };
        if !matched {
            return false;
        }
    }
    true
}

/// Apply all set actions from `entry` to a mutable clone of `route.attributes`.
fn apply_set_actions(attrs: &mut Vec<PathAttribute>, actions: &[SetAction]) {
    for action in actions {
        match action {
            SetAction::LocalPref { value } => {
                attrs.retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
                attrs.push(PathAttribute::LocalPref(*value));
            }
            SetAction::Med { value } => {
                attrs.retain(|a| !matches!(a, PathAttribute::Med(_)));
                attrs.push(PathAttribute::Med(*value));
            }
            SetAction::NextHop { addr } => {
                attrs.retain(|a| !matches!(a, PathAttribute::NextHop(_)));
                attrs.push(PathAttribute::NextHop(*addr));
            }
            SetAction::CommunityReplace { values } => {
                attrs.retain(|a| !matches!(a, PathAttribute::Community(_)));
                attrs.push(PathAttribute::Community(values.clone()));
            }
            SetAction::CommunityAdd { values } => {
                if let Some(PathAttribute::Community(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::Community(_)))
                {
                    for v in values {
                        if !existing.contains(v) {
                            existing.push(*v);
                        }
                    }
                } else {
                    attrs.push(PathAttribute::Community(values.clone()));
                }
            }
            SetAction::CommunityRemove { values } => {
                if let Some(PathAttribute::Community(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::Community(_)))
                {
                    existing.retain(|v| !values.contains(v));
                }
            }
            SetAction::ExtCommunityReplace { values } => {
                attrs.retain(|a| !matches!(a, PathAttribute::ExtCommunity(_)));
                attrs.push(PathAttribute::ExtCommunity(
                    values.iter().map(|v| v.0).collect(),
                ));
            }
            SetAction::ExtCommunityAdd { values } => {
                if let Some(PathAttribute::ExtCommunity(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::ExtCommunity(_)))
                {
                    for v in values {
                        if !existing.contains(&v.0) {
                            existing.push(v.0);
                        }
                    }
                } else {
                    attrs.push(PathAttribute::ExtCommunity(
                        values.iter().map(|v| v.0).collect(),
                    ));
                }
            }
            SetAction::LargeCommunityReplace { values } => {
                attrs.retain(|a| !matches!(a, PathAttribute::LargeCommunity(_)));
                let lcs = values
                    .iter()
                    .map(|v| LargeCommunity {
                        global_admin: v.global_admin,
                        local_data_1: v.local_data_1,
                        local_data_2: v.local_data_2,
                    })
                    .collect();
                attrs.push(PathAttribute::LargeCommunity(lcs));
            }
            SetAction::LargeCommunityAdd { values } => {
                if let Some(PathAttribute::LargeCommunity(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::LargeCommunity(_)))
                {
                    for v in values {
                        let lc = LargeCommunity {
                            global_admin: v.global_admin,
                            local_data_1: v.local_data_1,
                            local_data_2: v.local_data_2,
                        };
                        if !existing.iter().any(|e| {
                            e.global_admin == lc.global_admin
                                && e.local_data_1 == lc.local_data_1
                                && e.local_data_2 == lc.local_data_2
                        }) {
                            existing.push(lc);
                        }
                    }
                } else {
                    let lcs = values
                        .iter()
                        .map(|v| LargeCommunity {
                            global_admin: v.global_admin,
                            local_data_1: v.local_data_1,
                            local_data_2: v.local_data_2,
                        })
                        .collect();
                    attrs.push(PathAttribute::LargeCommunity(lcs));
                }
            }
            SetAction::LargeCommunityRemove { values } => {
                if let Some(PathAttribute::LargeCommunity(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::LargeCommunity(_)))
                {
                    existing.retain(|lc| {
                        !values.iter().any(|v| {
                            v.global_admin == lc.global_admin
                                && v.local_data_1 == lc.local_data_1
                                && v.local_data_2 == lc.local_data_2
                        })
                    });
                }
            }
            // NextHopV6 is for IPv6 route maps (Plan 20-02); no-op in IPv4 context.
            SetAction::NextHopV6 { .. } => {}
        }
    }
}

/// Evaluate all match clauses for `entry` against a `RouteV6`.
/// AF guard: MatchClause::PrefixList looks up only in `prefix_lists_v6` — if name not found
/// (e.g., because it was configured as an IPv4 prefix list), returns false (POL-02).
/// All other clauses (Community, AsPathContains, ExtCommunity, LargeCommunity) are AF-agnostic.
fn entry_matches_route_v6(
    entry: &RouteMapEntry,
    prefix_lists_v6: &HashMap<String, Vec<PrefixListEntryV6>>,
    route: &RouteV6,
) -> bool {
    for clause in &entry.match_clauses {
        let matched = match clause {
            MatchClause::PrefixList { name } => {
                // AF guard: only look in IPv6 prefix list map — IPv4-only names return false
                match prefix_lists_v6.get(name) {
                    Some(entries) => {
                        evaluate_prefix_list_v6(entries, &route.prefix)
                            == Some(PolicyAction::Permit)
                    }
                    None => false,
                }
            }
            MatchClause::Community { value } => route
                .attributes
                .iter()
                .any(|attr| matches!(attr, PathAttribute::Community(cvs) if cvs.contains(value))),
            MatchClause::AsPathContains { substring } => match route.as_path() {
                Some(path) => {
                    let serialized: String = path
                        .0
                        .iter()
                        .filter_map(|seg| match seg {
                            crate::bgp::attributes::AsPathSegment::Sequence(asns) => Some(
                                asns.iter()
                                    .map(|a| a.to_string())
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            ),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    serialized.contains(substring.as_str())
                }
                None => false,
            },
            MatchClause::ExtCommunity {
                type_byte,
                subtype_byte,
            } => route.attributes.iter().any(|attr| {
                if let PathAttribute::ExtCommunity(communities) = attr {
                    communities
                        .iter()
                        .any(|ec| ec[0] == *type_byte && ec[1] == *subtype_byte)
                } else {
                    false
                }
            }),
            MatchClause::LargeCommunity {
                global_admin,
                local_data_1,
                local_data_2,
            } => route.attributes.iter().any(|attr| {
                if let PathAttribute::LargeCommunity(lcs) = attr {
                    lcs.iter().any(|lc| {
                        lc.global_admin == *global_admin
                            && local_data_1.is_none_or(|v| lc.local_data_1 == v)
                            && local_data_2.is_none_or(|v| lc.local_data_2 == v)
                    })
                } else {
                    false
                }
            }),
        };
        if !matched {
            return false;
        }
    }
    true
}

/// Apply set actions to V6 route attributes.
/// SetAction::NextHopV6 rewrites MpReachNlri.next_hop_global (POL-03).
/// SetAction::NextHop (IPv4) is intentionally omitted — IPv4 next-hop must not apply to V6 routes.
/// All other actions (LocalPref, Med, Community*, ExtCommunity*, LargeCommunity*) are AF-agnostic.
fn apply_set_actions_v6(attrs: &mut Vec<PathAttribute>, actions: &[SetAction]) {
    for action in actions {
        match action {
            SetAction::LocalPref { value } => {
                attrs.retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
                attrs.push(PathAttribute::LocalPref(*value));
            }
            SetAction::Med { value } => {
                attrs.retain(|a| !matches!(a, PathAttribute::Med(_)));
                attrs.push(PathAttribute::Med(*value));
            }
            SetAction::NextHop { .. } => {
                // IPv4 next-hop is a no-op on V6 routes — do not add PathAttribute::NextHop
            }
            SetAction::NextHopV6 { addr } => {
                // Rewrite next_hop_global in MpReachNlri (POL-03)
                for attr in attrs.iter_mut() {
                    if let PathAttribute::MpReachNlri {
                        next_hop_global, ..
                    } = attr
                    {
                        *next_hop_global = *addr;
                    }
                }
            }
            SetAction::CommunityReplace { values } => {
                attrs.retain(|a| !matches!(a, PathAttribute::Community(_)));
                attrs.push(PathAttribute::Community(values.clone()));
            }
            SetAction::CommunityAdd { values } => {
                if let Some(PathAttribute::Community(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::Community(_)))
                {
                    for v in values {
                        if !existing.contains(v) {
                            existing.push(*v);
                        }
                    }
                } else {
                    attrs.push(PathAttribute::Community(values.clone()));
                }
            }
            SetAction::CommunityRemove { values } => {
                if let Some(PathAttribute::Community(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::Community(_)))
                {
                    existing.retain(|v| !values.contains(v));
                }
            }
            SetAction::ExtCommunityReplace { values } => {
                attrs.retain(|a| !matches!(a, PathAttribute::ExtCommunity(_)));
                attrs.push(PathAttribute::ExtCommunity(
                    values.iter().map(|v| v.0).collect(),
                ));
            }
            SetAction::ExtCommunityAdd { values } => {
                if let Some(PathAttribute::ExtCommunity(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::ExtCommunity(_)))
                {
                    for v in values {
                        if !existing.contains(&v.0) {
                            existing.push(v.0);
                        }
                    }
                } else {
                    attrs.push(PathAttribute::ExtCommunity(
                        values.iter().map(|v| v.0).collect(),
                    ));
                }
            }
            SetAction::LargeCommunityReplace { values } => {
                attrs.retain(|a| !matches!(a, PathAttribute::LargeCommunity(_)));
                let lcs = values
                    .iter()
                    .map(|v| LargeCommunity {
                        global_admin: v.global_admin,
                        local_data_1: v.local_data_1,
                        local_data_2: v.local_data_2,
                    })
                    .collect();
                attrs.push(PathAttribute::LargeCommunity(lcs));
            }
            SetAction::LargeCommunityAdd { values } => {
                if let Some(PathAttribute::LargeCommunity(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::LargeCommunity(_)))
                {
                    for v in values {
                        let lc = LargeCommunity {
                            global_admin: v.global_admin,
                            local_data_1: v.local_data_1,
                            local_data_2: v.local_data_2,
                        };
                        if !existing.iter().any(|e| {
                            e.global_admin == lc.global_admin
                                && e.local_data_1 == lc.local_data_1
                                && e.local_data_2 == lc.local_data_2
                        }) {
                            existing.push(lc);
                        }
                    }
                } else {
                    let lcs = values
                        .iter()
                        .map(|v| LargeCommunity {
                            global_admin: v.global_admin,
                            local_data_1: v.local_data_1,
                            local_data_2: v.local_data_2,
                        })
                        .collect();
                    attrs.push(PathAttribute::LargeCommunity(lcs));
                }
            }
            SetAction::LargeCommunityRemove { values } => {
                if let Some(PathAttribute::LargeCommunity(existing)) = attrs
                    .iter_mut()
                    .find(|a| matches!(a, PathAttribute::LargeCommunity(_)))
                {
                    existing.retain(|lc| {
                        !values.iter().any(|v| {
                            v.global_admin == lc.global_admin
                                && v.local_data_1 == lc.local_data_1
                                && v.local_data_2 == lc.local_data_2
                        })
                    });
                }
            }
        }
    }
}

/// Evaluate a route map against a RouteV6.
/// Uses AF-guarded entry_matches_route_v6 (IPv4-only prefix list names return no-match).
/// Permit → apply set actions on clone, return Some(modified_route).
/// Deny → return None.
/// No match → return None (implicit deny).
pub(crate) fn evaluate_route_map_v6(
    entries: &[RouteMapEntry],
    prefix_lists_v6: &HashMap<String, Vec<PrefixListEntryV6>>,
    route: &RouteV6,
) -> Option<RouteV6> {
    let mut sorted: Vec<&RouteMapEntry> = entries.iter().collect();
    sorted.sort_by_key(|e| e.seq);
    for entry in sorted {
        if entry_matches_route_v6(entry, prefix_lists_v6, route) {
            match entry.action {
                PolicyAction::Deny => return None,
                PolicyAction::Permit => {
                    let mut modified = route.clone();
                    apply_set_actions_v6(&mut modified.attributes, &entry.set_actions);
                    return Some(modified);
                }
            }
        }
    }
    None // implicit deny
}

/// Evaluate a route map against a route.
/// Entries sorted by seq ascending. First match wins.
/// Permit → apply set actions on clone, return Some(modified_route).
/// Deny → return None.
/// No match → return None (implicit deny).
pub(crate) fn evaluate_route_map(
    entries: &[RouteMapEntry],
    prefix_lists: &HashMap<String, Vec<PrefixListEntry>>,
    route: &Route,
) -> Option<Route> {
    let mut sorted: Vec<&RouteMapEntry> = entries.iter().collect();
    sorted.sort_by_key(|e| e.seq);
    for entry in sorted {
        if entry_matches_route(entry, prefix_lists, route) {
            match entry.action {
                PolicyAction::Deny => return None,
                PolicyAction::Permit => {
                    let mut modified = route.clone();
                    apply_set_actions(&mut modified.attributes, &entry.set_actions);
                    return Some(modified);
                }
            }
        }
    }
    None // implicit deny
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, PathAttribute};
    use crate::config::types::{
        MatchClause, PolicyAction, PrefixListEntry, RouteMapEntry, SetAction,
    };
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use std::collections::HashMap;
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

    fn make_route(prefix_str: &str, attrs: Vec<PathAttribute>) -> Route {
        Route {
            prefix: prefix_str.parse().unwrap(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_entry(
        seq: u32,
        action: PolicyAction,
        match_clauses: Vec<MatchClause>,
        set_actions: Vec<SetAction>,
    ) -> RouteMapEntry {
        RouteMapEntry {
            seq,
            action,
            match_clauses,
            set_actions,
        }
    }

    fn empty_prefix_lists() -> HashMap<String, Vec<PrefixListEntry>> {
        HashMap::new()
    }

    // ── Route map evaluation ────────────────────────────────────────────────

    // Test: empty route map → returns None (implicit deny)
    #[test]
    fn empty_route_map_returns_none() {
        let route = make_route("10.0.0.0/24", vec![]);
        assert!(evaluate_route_map(&[], &empty_prefix_lists(), &route).is_none());
    }

    // Test: single permit entry with no match clauses (matches everything) → returns Some(route clone)
    #[test]
    fn permit_entry_no_clauses_returns_route_clone() {
        let entries = vec![make_entry(10, PolicyAction::Permit, vec![], vec![])];
        let route = make_route("10.0.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route);
        assert!(result.is_some());
    }

    // Test: single deny entry with no match clauses → returns None
    #[test]
    fn deny_entry_no_clauses_returns_none() {
        let entries = vec![make_entry(10, PolicyAction::Deny, vec![], vec![])];
        let route = make_route("10.0.0.0/24", vec![]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_none());
    }

    // Test: permit entry seq=20 before deny entry seq=10 — evaluated in seq order: seq=10 deny fires first → None
    #[test]
    fn seq_order_deny_fires_before_permit() {
        let entries = vec![
            make_entry(20, PolicyAction::Permit, vec![], vec![]),
            make_entry(10, PolicyAction::Deny, vec![], vec![]),
        ];
        let route = make_route("10.0.0.0/24", vec![]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_none());
    }

    // Test: MatchClause::PrefixList — route prefix in permitted list → entry matches
    #[test]
    fn match_clause_prefix_list_matches() {
        let pl_entry = PrefixListEntry {
            seq: 10,
            action: PolicyAction::Permit,
            prefix: "10.0.0.0/8".parse().unwrap(),
            ge: Some(16),
            le: Some(24),
        };
        let mut prefix_lists = HashMap::new();
        prefix_lists.insert("MY-LIST".to_string(), vec![pl_entry]);

        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::PrefixList {
                name: "MY-LIST".to_string(),
            }],
            vec![],
        )];

        let route = make_route("10.1.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &prefix_lists, &route);
        assert!(result.is_some());
    }

    // Test: MatchClause::PrefixList — route prefix not in list → entry skipped
    #[test]
    fn match_clause_prefix_list_not_matching_skips_entry() {
        let pl_entry = PrefixListEntry {
            seq: 10,
            action: PolicyAction::Permit,
            prefix: "10.0.0.0/8".parse().unwrap(),
            ge: Some(16),
            le: Some(24),
        };
        let mut prefix_lists = HashMap::new();
        prefix_lists.insert("MY-LIST".to_string(), vec![pl_entry]);

        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::PrefixList {
                name: "MY-LIST".to_string(),
            }],
            vec![],
        )];

        // This prefix is not in the 10.0.0.0/8 range
        let route = make_route("192.168.0.0/24", vec![]);
        assert!(evaluate_route_map(&entries, &prefix_lists, &route).is_none());
    }

    // Test: MatchClause::Community — route carries community 65001:100 → entry matches
    #[test]
    fn match_clause_community_matches() {
        let community_value: u32 = (65001 << 16) | 100;
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::Community {
                value: community_value,
            }],
            vec![],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::Community(vec![community_value])],
        );
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_some());
    }

    // Test: MatchClause::AsPathContains — route AS_PATH contains "65001" substring → entry matches
    #[test]
    fn match_clause_as_path_contains_matches() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::AsPathContains {
                substring: "65001".to_string(),
            }],
            vec![],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::AsPath(AsPath(vec![
                AsPathSegment::Sequence(vec![65001, 65002]),
            ]))],
        );
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_some());
    }

    // Test: multiple match clauses in same entry — all must pass (AND logic); one failing skips entry
    #[test]
    fn multiple_match_clauses_and_logic_one_failing_skips_entry() {
        let community_value: u32 = (65001 << 16) | 100;
        // Route has community but no matching AS path
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![
                MatchClause::Community {
                    value: community_value,
                },
                MatchClause::AsPathContains {
                    substring: "65999".to_string(),
                }, // won't match
            ],
            vec![],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![
                PathAttribute::Community(vec![community_value]),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            ],
        );
        // Community matches but AsPathContains doesn't → entry skipped → implicit deny
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_none());
    }

    // ── Set actions ─────────────────────────────────────────────────────────

    // Test: SetAction::LocalPref — sets PathAttribute::LocalPref(value) in cloned route
    #[test]
    fn set_action_local_pref_applied_to_clone() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::LocalPref { value: 200 }],
        )];
        let route = make_route("10.0.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::LocalPref(200))));
    }

    // Test: SetAction::Med — sets PathAttribute::Med(value) in cloned route
    #[test]
    fn set_action_med_applied_to_clone() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::Med { value: 100 }],
        )];
        let route = make_route("10.0.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::Med(100))));
    }

    // Test: SetAction::NextHop — sets PathAttribute::NextHop(addr) in cloned route
    #[test]
    fn set_action_next_hop_applied_to_clone() {
        let nh = Ipv4Addr::new(192, 168, 1, 1);
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::NextHop { addr: nh }],
        )];
        let route = make_route("10.0.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::NextHop(x) if *x == nh)));
    }

    // Test: SetAction::CommunityReplace — removes existing Community, sets new one
    #[test]
    fn set_action_community_replace() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::CommunityReplace {
                values: vec![100, 200],
            }],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::Community(vec![999])]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let communities: Vec<&Vec<u32>> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::Community(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(communities.len(), 1);
        assert_eq!(communities[0], &vec![100u32, 200u32]);
    }

    // Test: SetAction::CommunityAdd — merges new values into existing Community without duplicates
    #[test]
    fn set_action_community_add_no_duplicates() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::CommunityAdd {
                values: vec![200, 300],
            }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::Community(vec![100, 200])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let communities: Vec<&Vec<u32>> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::Community(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(communities.len(), 1);
        let mut sorted = communities[0].clone();
        sorted.sort();
        assert_eq!(sorted, vec![100u32, 200u32, 300u32]);
    }

    // Test: SetAction::CommunityRemove — removes specified values from existing Community
    #[test]
    fn set_action_community_remove() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::CommunityRemove { values: vec![200] }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::Community(vec![100, 200, 300])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let communities: Vec<&Vec<u32>> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::Community(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(communities.len(), 1);
        assert_eq!(communities[0], &vec![100u32, 300u32]);
    }

    // Test: set actions apply to clone; original route attributes unchanged
    #[test]
    fn set_actions_apply_to_clone_original_unchanged() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::LocalPref { value: 300 }],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::LocalPref(100)]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        // Original unchanged
        assert!(route
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::LocalPref(100))));
        // Clone has new value
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::LocalPref(300))));
    }

    // ── ExtCommunity match tests ─────────────────────────────────────────────

    #[test]
    fn ext_community_match_type_subtype_matches() {
        // type_byte=0x00, subtype_byte=0x02 (route target style)
        let ec: [u8; 8] = [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64];
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::ExtCommunity {
                type_byte: 0x00,
                subtype_byte: 0x02,
            }],
            vec![],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::ExtCommunity(vec![ec])]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_some());
    }

    #[test]
    fn ext_community_match_no_attr_returns_none() {
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::ExtCommunity {
                type_byte: 0x00,
                subtype_byte: 0x02,
            }],
            vec![],
        )];
        // No ExtCommunity attribute in route
        let route = make_route("10.0.0.0/24", vec![]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_none());
    }

    #[test]
    fn ext_community_match_wrong_subtype_no_match() {
        let ec: [u8; 8] = [0x00, 0x03, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]; // subtype 3
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![
                MatchClause::ExtCommunity {
                    type_byte: 0x00,
                    subtype_byte: 0x02,
                }, // looking for subtype 2
            ],
            vec![],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::ExtCommunity(vec![ec])]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_none());
    }

    // ── LargeCommunity match tests ───────────────────────────────────────────

    #[test]
    fn large_community_match_global_admin_only() {
        use crate::bgp::attributes::LargeCommunity;
        let lc = LargeCommunity {
            global_admin: 65000,
            local_data_1: 100,
            local_data_2: 200,
        };
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::LargeCommunity {
                global_admin: 65000,
                local_data_1: None,
                local_data_2: None,
            }],
            vec![],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::LargeCommunity(vec![lc])]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_some());
    }

    #[test]
    fn large_community_match_exact_triple() {
        use crate::bgp::attributes::LargeCommunity;
        let lc = LargeCommunity {
            global_admin: 65000,
            local_data_1: 100,
            local_data_2: 200,
        };
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::LargeCommunity {
                global_admin: 65000,
                local_data_1: Some(100),
                local_data_2: Some(200),
            }],
            vec![],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::LargeCommunity(vec![lc])]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_some());
    }

    #[test]
    fn large_community_match_wrong_local_data_no_match() {
        use crate::bgp::attributes::LargeCommunity;
        let lc = LargeCommunity {
            global_admin: 65000,
            local_data_1: 999,
            local_data_2: 200,
        };
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::LargeCommunity {
                global_admin: 65000,
                local_data_1: Some(100),
                local_data_2: Some(200),
            }],
            vec![],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::LargeCommunity(vec![lc])]);
        assert!(evaluate_route_map(&entries, &empty_prefix_lists(), &route).is_none());
    }

    // ── ExtCommunity set action tests ────────────────────────────────────────

    #[test]
    fn set_action_ext_community_add_creates_if_absent() {
        use crate::config::types::ExtCommunityHex;
        let ec_bytes: [u8; 8] = [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64];
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::ExtCommunityAdd {
                values: vec![ExtCommunityHex(ec_bytes)],
            }],
        )];
        let route = make_route("10.0.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let found = result.attributes.iter().any(|a| {
            if let PathAttribute::ExtCommunity(ecs) = a {
                ecs.contains(&ec_bytes)
            } else {
                false
            }
        });
        assert!(found, "ExtCommunityAdd should create attribute when absent");
    }

    #[test]
    fn set_action_ext_community_add_appends_no_duplicates() {
        use crate::config::types::ExtCommunityHex;
        let existing: [u8; 8] = [0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01];
        let new_ec: [u8; 8] = [0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02];
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::ExtCommunityAdd {
                values: vec![
                    ExtCommunityHex(existing), // duplicate
                    ExtCommunityHex(new_ec),
                ],
            }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::ExtCommunity(vec![existing])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let ecs: Vec<_> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::ExtCommunity(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(ecs.len(), 1);
        assert_eq!(ecs[0].len(), 2, "should have 2 entries (no duplicate)");
    }

    #[test]
    fn set_action_ext_community_replace() {
        use crate::config::types::ExtCommunityHex;
        let old_ec: [u8; 8] = [0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01];
        let new_ec: [u8; 8] = [0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02];
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::ExtCommunityReplace {
                values: vec![ExtCommunityHex(new_ec)],
            }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::ExtCommunity(vec![old_ec])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let ecs: Vec<_> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::ExtCommunity(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(ecs.len(), 1);
        assert_eq!(ecs[0], &vec![new_ec]);
    }

    // ── LargeCommunity set action tests ─────────────────────────────────────

    #[test]
    fn set_action_large_community_add_creates_if_absent() {
        use crate::config::types::LargeCommunityConfig;
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::LargeCommunityAdd {
                values: vec![LargeCommunityConfig {
                    global_admin: 65000,
                    local_data_1: 1,
                    local_data_2: 2,
                }],
            }],
        )];
        let route = make_route("10.0.0.0/24", vec![]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let found = result.attributes.iter().any(|a| {
            if let PathAttribute::LargeCommunity(lcs) = a {
                lcs.iter().any(|lc| {
                    lc.global_admin == 65000 && lc.local_data_1 == 1 && lc.local_data_2 == 2
                })
            } else {
                false
            }
        });
        assert!(
            found,
            "LargeCommunityAdd should create attribute when absent"
        );
    }

    #[test]
    fn set_action_large_community_add_appends_no_duplicates() {
        use crate::bgp::attributes::LargeCommunity;
        use crate::config::types::LargeCommunityConfig;
        let existing = LargeCommunity {
            global_admin: 65000,
            local_data_1: 1,
            local_data_2: 2,
        };
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::LargeCommunityAdd {
                values: vec![
                    LargeCommunityConfig {
                        global_admin: 65000,
                        local_data_1: 1,
                        local_data_2: 2,
                    }, // dup
                    LargeCommunityConfig {
                        global_admin: 65000,
                        local_data_1: 3,
                        local_data_2: 4,
                    }, // new
                ],
            }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::LargeCommunity(vec![existing])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let lcs: Vec<_> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::LargeCommunity(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(lcs.len(), 1);
        assert_eq!(lcs[0].len(), 2, "should have 2 entries (no duplicate)");
    }

    #[test]
    fn set_action_large_community_replace() {
        use crate::bgp::attributes::LargeCommunity;
        use crate::config::types::LargeCommunityConfig;
        let old_lc = LargeCommunity {
            global_admin: 65000,
            local_data_1: 1,
            local_data_2: 2,
        };
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::LargeCommunityReplace {
                values: vec![LargeCommunityConfig {
                    global_admin: 99999,
                    local_data_1: 10,
                    local_data_2: 20,
                }],
            }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::LargeCommunity(vec![old_lc])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let lcs: Vec<_> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::LargeCommunity(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(lcs.len(), 1);
        assert_eq!(lcs[0].len(), 1);
        assert_eq!(lcs[0][0].global_admin, 99999);
    }

    #[test]
    fn set_action_large_community_remove() {
        use crate::bgp::attributes::LargeCommunity;
        use crate::config::types::LargeCommunityConfig;
        let lc1 = LargeCommunity {
            global_admin: 65000,
            local_data_1: 1,
            local_data_2: 2,
        };
        let lc2 = LargeCommunity {
            global_admin: 65000,
            local_data_1: 3,
            local_data_2: 4,
        };
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::LargeCommunityRemove {
                values: vec![LargeCommunityConfig {
                    global_admin: 65000,
                    local_data_1: 1,
                    local_data_2: 2,
                }],
            }],
        )];
        let route = make_route(
            "10.0.0.0/24",
            vec![PathAttribute::LargeCommunity(vec![lc1, lc2])],
        );
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        let lcs: Vec<_> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::LargeCommunity(v) = a {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(lcs.len(), 1);
        assert_eq!(lcs[0].len(), 1);
        assert_eq!(lcs[0][0].local_data_1, 3); // lc1 removed, lc2 remains
    }

    // ── Full evaluate_route_map integration ──────────────────────────────────

    #[test]
    fn full_evaluate_ext_community_match_large_community_set() {
        use crate::config::types::LargeCommunityConfig;
        let ec: [u8; 8] = [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64];
        let entries = vec![make_entry(
            10,
            PolicyAction::Permit,
            vec![MatchClause::ExtCommunity {
                type_byte: 0x00,
                subtype_byte: 0x02,
            }],
            vec![SetAction::LargeCommunityAdd {
                values: vec![LargeCommunityConfig {
                    global_admin: 65000,
                    local_data_1: 1,
                    local_data_2: 99,
                }],
            }],
        )];
        let route = make_route("10.0.0.0/24", vec![PathAttribute::ExtCommunity(vec![ec])]);
        let result = evaluate_route_map(&entries, &empty_prefix_lists(), &route).unwrap();
        // Should still have ExtCommunity
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::ExtCommunity(_))));
        // Should have new LargeCommunity
        let found = result.attributes.iter().any(|a| {
            if let PathAttribute::LargeCommunity(lcs) = a {
                lcs.iter()
                    .any(|lc| lc.global_admin == 65000 && lc.local_data_2 == 99)
            } else {
                false
            }
        });
        assert!(found);
    }

    // ── RouteV6 helper functions ─────────────────────────────────────────────

    fn make_route_v6(prefix_str: &str, attrs: Vec<PathAttribute>) -> RouteV6 {
        use crate::rib::types::{PeerInfo, RouteSource};
        use std::net::{Ipv4Addr, SocketAddr};
        use std::str::FromStr;
        use std::time::Instant;
        RouteV6 {
            prefix: prefix_str.parse().unwrap(),
            attributes: attrs,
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

    fn empty_prefix_lists_v6() -> HashMap<String, Vec<crate::config::types::PrefixListEntryV6>> {
        HashMap::new()
    }

    fn make_entry_v6(
        seq: u32,
        action: PolicyAction,
        match_clauses: Vec<MatchClause>,
        set_actions: Vec<SetAction>,
    ) -> RouteMapEntry {
        RouteMapEntry {
            seq,
            action,
            match_clauses,
            set_actions,
        }
    }

    // ── evaluate_route_map_v6 tests ──────────────────────────────────────────

    // Test: empty route map → None (implicit deny)
    #[test]
    fn v6_empty_route_map_returns_none() {
        let route = make_route_v6("2001:db8::/32", vec![]);
        assert!(evaluate_route_map_v6(&[], &empty_prefix_lists_v6(), &route).is_none());
    }

    // Test: permit entry with no clauses → Some(cloned RouteV6)
    #[test]
    fn v6_permit_entry_no_clauses_returns_route_clone() {
        let entries = vec![make_entry_v6(10, PolicyAction::Permit, vec![], vec![])];
        let route = make_route_v6("2001:db8::/32", vec![]);
        assert!(evaluate_route_map_v6(&entries, &empty_prefix_lists_v6(), &route).is_some());
    }

    // Test: deny entry with no clauses → None
    #[test]
    fn v6_deny_entry_no_clauses_returns_none() {
        let entries = vec![make_entry_v6(10, PolicyAction::Deny, vec![], vec![])];
        let route = make_route_v6("2001:db8::/32", vec![]);
        assert!(evaluate_route_map_v6(&entries, &empty_prefix_lists_v6(), &route).is_none());
    }

    // ── AF guard (POL-02) ────────────────────────────────────────────────────

    // Test: PrefixList name that only exists in IPv4 (not in prefix_lists_v6) → AF guard returns false
    #[test]
    fn v6_af_guard_ipv4_only_prefix_list_name_returns_false() {
        // "IPV4-ONLY" not in prefix_lists_v6 map → entry does not match
        let entries = vec![make_entry_v6(
            10,
            PolicyAction::Permit,
            vec![MatchClause::PrefixList {
                name: "IPV4-ONLY".to_string(),
            }],
            vec![],
        )];
        let route = make_route_v6("2001:db8::/32", vec![]);
        // Empty prefix_lists_v6 — name not found → AF guard fires → None
        assert!(evaluate_route_map_v6(&entries, &empty_prefix_lists_v6(), &route).is_none());
    }

    // Test: PrefixList name in prefix_lists_v6 that matches → entry matches
    #[test]
    fn v6_prefix_list_in_v6_map_matches() {
        use crate::config::types::{PolicyAction as PA, PrefixListEntryV6};
        let pl_entry = PrefixListEntryV6 {
            seq: 10,
            action: PA::Permit,
            prefix: "2001:db8::/32".parse().unwrap(),
            ge: Some(32),
            le: Some(48),
        };
        let mut pls_v6 = HashMap::new();
        pls_v6.insert("V6-LIST".to_string(), vec![pl_entry]);

        let entries = vec![make_entry_v6(
            10,
            PolicyAction::Permit,
            vec![MatchClause::PrefixList {
                name: "V6-LIST".to_string(),
            }],
            vec![],
        )];
        let route = make_route_v6("2001:db8:1::/48", vec![]);
        assert!(evaluate_route_map_v6(&entries, &pls_v6, &route).is_some());
    }

    // ── apply_set_actions_v6 tests ───────────────────────────────────────────

    // Test: SetAction::NextHopV6 rewrites MpReachNlri.next_hop_global
    #[test]
    fn v6_set_action_next_hop_v6_rewrites_mp_reach_nlri() {
        use std::net::Ipv6Addr;
        let original_nh = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1);
        let new_nh = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 2);
        let prefix: ipnetwork::Ipv6Network = "2001:db8::/32".parse().unwrap();
        let attrs = vec![PathAttribute::MpReachNlri {
            afi: 2,
            safi: 1,
            next_hop_global: original_nh,
            next_hop_link_local: None,
            nlri: vec![prefix],
        }];
        let entries = vec![make_entry_v6(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::NextHopV6 { addr: new_nh }],
        )];
        let route = make_route_v6("2001:db8::/32", attrs);
        let result = evaluate_route_map_v6(&entries, &empty_prefix_lists_v6(), &route).unwrap();
        let found = result.attributes.iter().any(|a| {
            if let PathAttribute::MpReachNlri {
                next_hop_global, ..
            } = a
            {
                *next_hop_global == new_nh
            } else {
                false
            }
        });
        assert!(
            found,
            "NextHopV6 must rewrite next_hop_global in MpReachNlri"
        );
    }

    // Test: SetAction::NextHop (IPv4) is no-op on V6 route — must NOT add PathAttribute::NextHop
    #[test]
    fn v6_set_action_ipv4_next_hop_is_noop() {
        use std::net::Ipv4Addr;
        let nh = Ipv4Addr::new(192, 168, 1, 1);
        let entries = vec![make_entry_v6(
            10,
            PolicyAction::Permit,
            vec![],
            vec![SetAction::NextHop { addr: nh }],
        )];
        let route = make_route_v6("2001:db8::/32", vec![]);
        let result = evaluate_route_map_v6(&entries, &empty_prefix_lists_v6(), &route).unwrap();
        // Must NOT have PathAttribute::NextHop (IPv4 next-hop must not be added to V6 route)
        let has_v4_nh = result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::NextHop(_)));
        assert!(
            !has_v4_nh,
            "IPv4 NextHop must not be added to V6 route attributes"
        );
    }

    // Test: SetAction::LocalPref / SetAction::Med work on V6 (AF-agnostic)
    #[test]
    fn v6_set_action_local_pref_and_med_work() {
        let entries = vec![make_entry_v6(
            10,
            PolicyAction::Permit,
            vec![],
            vec![
                SetAction::LocalPref { value: 200 },
                SetAction::Med { value: 50 },
            ],
        )];
        let route = make_route_v6("2001:db8::/32", vec![]);
        let result = evaluate_route_map_v6(&entries, &empty_prefix_lists_v6(), &route).unwrap();
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::LocalPref(200))));
        assert!(result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::Med(50))));
    }
}
