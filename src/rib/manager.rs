use std::collections::HashMap;
use std::net::SocketAddr;
use tokio::sync::mpsc;
use ipnetwork::Ipv4Network;
use crate::bgp::attributes::PathAttribute;
use crate::bgp::update::{ParsedUpdate, encode_update};
use crate::rib::types::{Route, RouteSource, PeerInfo};
use crate::rib::{AdjRibIn, LocRib, AdjRibOut};
use crate::decision::select_best;

pub enum RibCommand {
    UpdateReceived {
        peer: SocketAddr,
        update: ParsedUpdate,
        peer_info: PeerInfo,
        route_source: RouteSource,
    },
    PeerDown {
        peer: SocketAddr,
    },
    PeerUp {
        peer: SocketAddr,
        sender: mpsc::Sender<crate::session::PeerCommand>,
    },
}

pub struct RibManager {
    adj_rib_in: AdjRibIn,
    loc_rib: LocRib,
    adj_rib_out: AdjRibOut,
    rx: mpsc::Receiver<RibCommand>,
    peer_senders: HashMap<SocketAddr, mpsc::Sender<crate::session::PeerCommand>>,
}

impl RibManager {
    pub fn new(rx: mpsc::Receiver<RibCommand>) -> Self {
        Self {
            adj_rib_in: AdjRibIn::new(),
            loc_rib: LocRib::new(),
            adj_rib_out: AdjRibOut::new(),
            rx,
            peer_senders: HashMap::new(),
        }
    }

    pub async fn run(mut self) {
        while let Some(cmd) = self.rx.recv().await {
            match cmd {
                RibCommand::UpdateReceived { peer, update, peer_info, route_source } => {
                    self.handle_update(peer, update, peer_info, route_source);
                }
                RibCommand::PeerDown { peer } => {
                    self.handle_peer_down(peer);
                }
                RibCommand::PeerUp { peer, sender } => {
                    self.peer_senders.insert(peer, sender);
                }
            }
        }
    }

    /// Synchronous UPDATE handler — testable without Tokio runtime.
    pub fn handle_update(
        &mut self,
        peer: SocketAddr,
        update: ParsedUpdate,
        peer_info: PeerInfo,
        route_source: RouteSource,
    ) {
        use std::time::Instant;
        // 1. Process withdrawals
        for prefix in &update.withdrawn {
            self.adj_rib_in.withdraw(peer, prefix);
            // Re-run decision for this prefix
            let candidates: Vec<Route> = self.adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(_, r)| r.clone())
                .collect();
            match select_best(&candidates) {
                Some(best) => self.loc_rib.insert_best(*prefix, best.clone()),
                None => self.loc_rib.remove(prefix),
            }
        }
        // 2. Process NLRI announcements
        for prefix in &update.nlri {
            let route = Route {
                prefix: *prefix,
                attributes: update.attributes.clone(),
                source: route_source.clone(),
                peer_info: peer_info.clone(),
                received_at: Instant::now(),
            };
            self.adj_rib_in.insert(peer, *prefix, route);
            // Re-run decision for this prefix
            let candidates: Vec<Route> = self.adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(_, r)| r.clone())
                .collect();
            if let Some(best) = select_best(&candidates) {
                self.loc_rib.insert_best(*prefix, best.clone());
            }
        }
    }

    pub fn handle_peer_down(&mut self, peer: SocketAddr) {
        // Collect affected prefixes before mutating
        let affected: Vec<Ipv4Network> = self.adj_rib_in
            .peer_routes(peer)
            .into_iter()
            .map(|(prefix, _)| prefix)
            .collect();
        self.adj_rib_in.remove_peer(peer);
        self.adj_rib_out.remove_peer(peer);
        for prefix in affected {
            let candidates: Vec<Route> = self.adj_rib_in
                .routes_for_prefix(&prefix)
                .into_iter()
                .map(|(_, r)| r.clone())
                .collect();
            match select_best(&candidates) {
                Some(best) => self.loc_rib.insert_best(prefix, best.clone()),
                None => self.loc_rib.remove(&prefix),
            }
        }
    }
}

/// Group routes by attribute fingerprint; encode one UPDATE per group.
/// Prevents one-UPDATE-per-NLRI flood (RFC efficiency).
pub fn pack_updates(routes: &[(Ipv4Network, &Route)]) -> Vec<Vec<u8>> {
    // Group by serialized attribute bytes (use encode as fingerprint key)
    let mut groups: HashMap<Vec<u8>, (Vec<PathAttribute>, Vec<Ipv4Network>)> = HashMap::new();
    for (prefix, route) in routes {
        let key = encode_attr_key(&route.attributes);
        let entry = groups.entry(key).or_insert_with(|| (route.attributes.clone(), Vec::new()));
        entry.1.push(*prefix);
    }
    groups.into_values().map(|(attrs, prefixes)| {
        let update = ParsedUpdate { withdrawn: vec![], attributes: attrs, nlri: prefixes };
        encode_update(&update)
    }).collect()
}

fn encode_attr_key(attrs: &[PathAttribute]) -> Vec<u8> {
    // Use encode_update on a minimal ParsedUpdate with no NLRI as the fingerprint
    let update = ParsedUpdate { withdrawn: vec![], attributes: attrs.to_vec(), nlri: vec![] };
    encode_update(&update)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;
    use ipnetwork::Ipv4Network;
    use crate::bgp::attributes::{PathAttribute, Origin};
    use crate::rib::types::{PeerInfo, Route, RouteSource};

    fn peer_a() -> SocketAddr {
        SocketAddr::from_str("10.0.0.1:179").unwrap()
    }

    fn peer_b() -> SocketAddr {
        SocketAddr::from_str("10.0.0.2:179").unwrap()
    }

    fn make_peer_info(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("expected IPv4"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65001,
        }
    }

    fn prefix_10_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap()
    }

    fn prefix_192_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(192, 168, 0, 0), 24).unwrap()
    }

    fn make_route_with_nh(peer: SocketAddr, prefix: Ipv4Network, next_hop: Ipv4Addr) -> Route {
        Route {
            prefix,
            attributes: vec![PathAttribute::NextHop(next_hop)],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer),
            received_at: Instant::now(),
        }
    }

    fn make_route_with_attrs(peer: SocketAddr, prefix: Ipv4Network, attrs: Vec<PathAttribute>) -> Route {
        Route {
            prefix,
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer),
            received_at: Instant::now(),
        }
    }

    // ── pack_updates tests ───────────────────────────────────────────────────

    #[test]
    fn pack_updates_empty_routes_returns_empty() {
        let result = pack_updates(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn pack_updates_three_routes_identical_attrs_produces_one_update() {
        let p1 = Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap();
        let p2 = Ipv4Network::new(Ipv4Addr::new(10, 1, 0, 0), 24).unwrap();
        let p3 = Ipv4Network::new(Ipv4Addr::new(10, 2, 0, 0), 24).unwrap();
        let attrs = vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
        ];
        let r1 = make_route_with_attrs(peer_a(), p1, attrs.clone());
        let r2 = make_route_with_attrs(peer_a(), p2, attrs.clone());
        let r3 = make_route_with_attrs(peer_a(), p3, attrs.clone());
        let routes = vec![(p1, &r1), (p2, &r2), (p3, &r3)];
        let result = pack_updates(&routes);
        assert_eq!(result.len(), 1, "identical attrs → single packed UPDATE");
    }

    #[test]
    fn pack_updates_different_next_hop_produces_two_updates() {
        let p1 = Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap();
        let p2 = Ipv4Network::new(Ipv4Addr::new(10, 1, 0, 0), 24).unwrap();
        let r1 = make_route_with_nh(peer_a(), p1, Ipv4Addr::new(10, 0, 0, 1));
        let r2 = make_route_with_nh(peer_a(), p2, Ipv4Addr::new(10, 0, 0, 2));
        let routes = vec![(p1, &r1), (p2, &r2)];
        let result = pack_updates(&routes);
        assert_eq!(result.len(), 2, "different NEXT_HOP → two separate UPDATEs");
    }

    // ── handle_update tests ──────────────────────────────────────────────────

    fn make_rib_manager_no_channel() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx), tx)
    }

    #[test]
    fn handle_update_inserts_into_adj_rib_in_and_loc_rib() {
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        // adj_rib_in should have 1 entry for this prefix
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1);
        // loc_rib should have the best route
        assert!(mgr.loc_rib.best_for_prefix(&prefix).is_some());
    }

    // ── handle_peer_down tests ───────────────────────────────────────────────

    #[test]
    fn handle_peer_down_clears_adj_rib_in_for_downed_peer() {
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],
        };
        // First insert a route from peer_a
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        assert_eq!(mgr.adj_rib_in.routes_for_prefix(&prefix).len(), 1);
        // Now peer_a goes down
        mgr.handle_peer_down(peer_a());
        // adj_rib_in should have no routes for this prefix
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(routes.is_empty(), "adj_rib_in must be empty after peer down");
    }

    #[test]
    fn handle_peer_down_with_two_peers_keeps_remaining_peer_route() {
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        let prefix = prefix_192_24();
        // Insert routes from both peers
        let update_a = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],
        };
        let update_b = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Egp)],
            nlri: vec![prefix],
        };
        mgr.handle_update(peer_a(), update_a, make_peer_info(peer_a()), RouteSource::Ebgp { remote_as: 65001 });
        mgr.handle_update(peer_b(), update_b, make_peer_info(peer_b()), RouteSource::Ebgp { remote_as: 65002 });
        assert_eq!(mgr.adj_rib_in.routes_for_prefix(&prefix).len(), 2);
        // Bring down peer_a
        mgr.handle_peer_down(peer_a());
        // Peer B's route should still be in adj_rib_in and loc_rib
        let remaining = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, peer_b());
        // loc_rib should still have a best route
        assert!(mgr.loc_rib.best_for_prefix(&prefix).is_some());
    }
}
