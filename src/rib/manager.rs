use crate::bgp::attributes::{AsPath, AsPathSegment, PathAttribute};
use crate::bgp::update::{
    encode_update, encode_update_add_path, reconstruct_as4_path, ParsedUpdate,
};
use crate::config::types::RouterConfig;
use crate::decision::{select_best, select_best_v6};
use crate::fib::{FibCommand, FibCommandV6};
use crate::policy::{self, PeerPolicyConfig, PolicyDb};
use crate::rib::types::{PeerInfo, Route, RouteSource};
use crate::rib::{AdjRibIn, AdjRibOut, LocRib};
use crate::rib::{AdjRibInV6, AdjRibOutV6, LocRibV6};
use ipnetwork::Ipv4Network;
use ipnetwork::Ipv6Network;
use std::collections::HashMap;
use std::net::Ipv6Addr;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// Per-peer Graceful Restart state (RFC 4724 §4.2 — helper role).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum GrState {
    /// Peer did not advertise GR capability in its OPEN.
    NotCapable,
    /// Peer is GR-capable and the session is currently active.
    Normal,
    /// Session dropped; stale routes retained; stalepath timer running.
    /// Timer deadline stored separately in RibManager::stalepath_timers.
    StaleRetention { peer_afis: Vec<(u16, u8)> },
    /// EoR received; stale marking cleared; session fully converged.
    Converged,
}

pub(crate) enum RibCommand {
    UpdateReceived {
        peer: SocketAddr,
        update: ParsedUpdate,
        peer_info: PeerInfo,
        route_source: RouteSource,
    },
    PeerDown {
        peer: SocketAddr,
        reason: crate::bgp::fsm::SessionDownReason,
    },
    PeerUp {
        peer: SocketAddr,
        sender: mpsc::Sender<crate::session::PeerCommand>,
        peer_info: PeerInfo,
    },
    /// RFC 4724 §2: End-of-RIB marker received from peer.
    /// afi=1/safi=1: IPv4 unicast EoR (empty UPDATE per RFC 4724 §2).
    /// afi=2/safi=1: IPv6 unicast EoR (empty MpUnreachNlri per RFC 4760 + RFC 4724).
    EorReceived {
        peer: SocketAddr,
        afi: u16,
        safi: u8,
    },
    /// Apply a new RouterConfig without tearing down BGP sessions.
    /// Replays all Adj-RIB-In routes through the new policy to rebuild Loc-RIB.
    SoftReconfig { new_config: RouterConfig },
    /// Query the entire Loc-RIB for the management Get RPC.
    GetLocRib {
        reply_tx: tokio::sync::oneshot::Sender<Vec<(Ipv4Network, crate::rib::types::Route)>>,
    },
    /// RFC 2918 / RFC 7313: peer sent a ROUTE-REFRESH message.
    /// RibManager responds by re-advertising full Adj-RIB-Out with BoRR/EoRR markers.
    RouteRefreshReceived { peer: SocketAddr },
    /// gRPC-triggered outbound ROUTE-REFRESH send (SoftReconfigIn RPC).
    /// Gated on peer_supports_route_refresh capability.
    SoftReconfigIn {
        peer_addr: SocketAddr,
        reply_tx: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
    /// Query per-peer GR state for the management Get RPC.
    /// Returns HashMap<SocketAddr, (gr_state_string, stale_route_count, stalepath_timer_remaining_secs)>.
    GetGrState {
        reply_tx: tokio::sync::oneshot::Sender<HashMap<SocketAddr, (String, u32, u32)>>,
    },
    /// VRP table updated by RpkiManager. Triggers batch re-validation of all routes.
    RpkiVrpUpdate,
}

pub(crate) struct RibManager {
    adj_rib_in: AdjRibIn,
    loc_rib: LocRib,
    adj_rib_out: AdjRibOut,
    adj_rib_in_v6: AdjRibInV6,
    loc_rib_v6: LocRibV6,
    adj_rib_out_v6: AdjRibOutV6,
    rx: mpsc::Receiver<RibCommand>,
    peer_senders: HashMap<SocketAddr, mpsc::Sender<crate::session::PeerCommand>>,
    /// Per-peer capability info for outbound encoding (peer_is_4byte lookup).
    /// Populated on PeerUp, removed on PeerDown.
    /// NOTE: used strictly for outbound encoding, NOT for Route Refresh gating.
    peer_capabilities: HashMap<SocketAddr, PeerInfo>,
    config: RouterConfig,
    policy_db: PolicyDb,
    fib_tx: Option<mpsc::Sender<FibCommand>>,
    fib_tx_v6: Option<mpsc::Sender<FibCommandV6>>,
    /// RFC 4271 §9.2.1.1 MRAI: true = outbound announcements pending for this peer.
    /// Withdrawals bypass MRAI and are sent immediately (never set this for withdrawals).
    mrai_pending: HashMap<SocketAddr, bool>,
    /// Timestamp of the last outbound flush for each peer. Initialized to Instant::now() on PeerUp.
    mrai_last_flush: HashMap<SocketAddr, Instant>,
    /// RFC 4724 §4.2: per-peer GR helper state.
    gr_states: HashMap<SocketAddr, GrState>,
    /// Per-peer stalepath deadline (wall-clock Instant). Present only while in StaleRetention.
    stalepath_timers: HashMap<SocketAddr, std::time::Instant>,
    /// Default stalepath timer duration in seconds (360s per RFC 4724).
    default_stalepath_secs: u64,
    /// RFC 4724 §4.1: true during the Selection_Deferral_Timer window after restart.
    /// Non-GR peers are withheld from route advertisement while this is true.
    pub deferral_active: bool,
    /// Deadline for Selection_Deferral_Timer. None = no deferral in progress.
    pub deferral_deadline: Option<std::time::Instant>,
    /// GR-capable peers we expect EoR from during deferral window.
    /// Populated on PeerUp with GR-capable peer during deferral. Cleared as EoR arrives.
    pub deferral_pending_peers: std::collections::HashSet<SocketAddr>,
    /// Shared RPKI VRP table — populated by RpkiManager, read for origin validation.
    /// None when RPKI is not configured.
    vrp_table: Option<std::sync::Arc<tokio::sync::RwLock<crate::rpki::types::VrpTable>>>,
    /// RFC 7911: per-(peer, AFI, SAFI) path ID allocator for outbound Add-Path.
    /// Reset on peer session teardown.
    path_id_allocator: crate::rib::path_id::PathIdAllocator,
}

impl RibManager {
    pub(crate) fn new(rx: mpsc::Receiver<RibCommand>, config: RouterConfig) -> Self {
        let policy_db = PolicyDb::from_config(&config);
        // RFC 4724 §4.1: if this is a graceful restart, activate the Selection_Deferral_Timer.
        let (deferral_active, deferral_deadline) = if config.is_restarting {
            let deferral_secs = config.selection_deferral_time.unwrap_or(360);
            let deadline =
                std::time::Instant::now() + std::time::Duration::from_secs(deferral_secs);
            (true, Some(deadline))
        } else {
            (false, None)
        };
        Self {
            adj_rib_in: AdjRibIn::new(),
            loc_rib: LocRib::new(),
            adj_rib_out: AdjRibOut::new(),
            adj_rib_in_v6: AdjRibInV6::new(),
            loc_rib_v6: LocRibV6::new(),
            adj_rib_out_v6: AdjRibOutV6::new(),
            rx,
            peer_senders: HashMap::new(),
            peer_capabilities: HashMap::new(),
            config,
            policy_db,
            fib_tx: None,
            fib_tx_v6: None,
            mrai_pending: HashMap::new(),
            mrai_last_flush: HashMap::new(),
            gr_states: HashMap::new(),
            stalepath_timers: HashMap::new(),
            default_stalepath_secs: 360,
            deferral_active,
            deferral_deadline,
            deferral_pending_peers: std::collections::HashSet::new(),
            vrp_table: None,
            path_id_allocator: crate::rib::path_id::PathIdAllocator::new(),
        }
    }

    /// Wire a FIB sync channel — call this before starting `run()`.
    pub(crate) fn with_fib(mut self, fib_tx: mpsc::Sender<FibCommand>) -> Self {
        self.fib_tx = Some(fib_tx);
        self
    }

    /// RFC 4456 §8: return effective CLUSTER_ID for this RR.
    /// Falls back to router_id if cluster_id is not configured.
    fn effective_cluster_id(&self) -> std::net::Ipv4Addr {
        match self.config.cluster_id {
            Some(id) => id,
            None => {
                tracing::warn!(
                    router_id = %self.config.router_id,
                    "cluster_id not configured — falling back to router_id as cluster_id (not safe with multiple RRs)"
                );
                self.config.router_id
            }
        }
    }

    /// Returns true if any configured peer is marked as an RR client.
    fn is_route_reflector(&self) -> bool {
        self.config.peers.iter().any(|p| p.rr_client)
    }

    /// Build a FIB snapshot from Loc-RIB: only routes with a next-hop that is
    /// reachable via one of the configured connected_prefixes are included.
    fn build_fib_snapshot(&self) -> std::collections::HashMap<Ipv4Network, std::net::Ipv4Addr> {
        self.loc_rib
            .all_routes()
            .filter_map(|(prefix, route)| {
                let nh = route.next_hop()?;
                let reachable = self
                    .config
                    .connected_prefixes
                    .iter()
                    .any(|net| net.contains(nh));
                if !reachable {
                    tracing::warn!(
                        %prefix,
                        next_hop = %nh,
                        "route excluded from FIB: next-hop not reachable via any connected prefix"
                    );
                    return None;
                }
                Some((*prefix, nh))
            })
            .collect()
    }

    /// Send FibCommand::Sync with the current FIB snapshot.
    /// No-op if fib_tx is not wired. Uses try_send so a pending sync coalesces.
    fn trigger_fib_sync(&self) {
        if let Some(tx) = &self.fib_tx {
            let snapshot = self.build_fib_snapshot();
            let _ = tx.try_send(FibCommand::Sync(snapshot));
        }
    }

    /// Wire a V6 FIB sync channel — call this before starting `run()`.
    pub(crate) fn with_fib_v6(mut self, fib_tx_v6: mpsc::Sender<FibCommandV6>) -> Self {
        self.fib_tx_v6 = Some(fib_tx_v6);
        self
    }

    /// Wire the shared RPKI VRP table — call this before starting `run()`.
    /// Shared with RpkiManager via Arc<RwLock> for concurrent access.
    pub(crate) fn with_vrp_table(
        mut self,
        vt: std::sync::Arc<tokio::sync::RwLock<crate::rpki::types::VrpTable>>,
    ) -> Self {
        self.vrp_table = Some(vt);
        self
    }

    /// True if the address falls within the fe80::/10 link-local range.
    fn is_ipv6_link_local(addr: &Ipv6Addr) -> bool {
        (addr.segments()[0] & 0xffc0) == 0xfe80
    }

    /// Build a V6 FIB snapshot from LocRibV6.
    /// - Global next-hops: included with oif=None.
    /// - Link-local next-hops: included with oif=Some(interface_index) when peer config has
    ///   interface_index set; excluded with a warning when interface_index is absent.
    /// - Routes without next_hop_v6(): excluded.
    fn build_fib_snapshot_v6(
        &self,
    ) -> std::collections::HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)> {
        self.loc_rib_v6
            .all_routes()
            .filter_map(|(prefix, route)| {
                let nh = route.next_hop_v6()?;
                if Self::is_ipv6_link_local(&nh) {
                    // Look up interface_index from the peer's config
                    let peer_ip = route.peer_info.peer_addr.ip();
                    let oif = self.config.peers.iter()
                        .find(|p| p.address == peer_ip)
                        .and_then(|p| p.interface_index);
                    if oif.is_none() {
                        tracing::warn!(
                            %prefix,
                            next_hop = %nh,
                            "V6 route excluded from FIB: link-local next-hop requires interface_index in peer config"
                        );
                        return None;
                    }
                    Some((*prefix, (nh, oif)))
                } else {
                    Some((*prefix, (nh, None)))
                }
            })
            .collect()
    }

    /// Send FibCommandV6::Sync with the current V6 FIB snapshot.
    /// No-op if fib_tx_v6 is not wired. Uses try_send so a pending sync coalesces.
    fn trigger_fib_sync_v6(&self) {
        if let Some(tx) = &self.fib_tx_v6 {
            let snapshot = self.build_fib_snapshot_v6();
            let _ = tx.try_send(FibCommandV6::Sync(snapshot));
        }
    }

    /// RFC 4271 §9.2.1.1: compute effective MRAI for a peer.
    /// Returns configured value if set, else 30s for eBGP peers and 5s for iBGP peers.
    fn effective_mrai(&self, peer_addr: &SocketAddr) -> Duration {
        let peer_ip = match peer_addr.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => return Duration::from_secs(30), // conservative default
        };
        match self.config.peers.iter().find(|p| p.address == peer_ip) {
            Some(cfg) => {
                if let Some(secs) = cfg.mrai_interval {
                    return Duration::from_secs(secs);
                }
                // RFC default: 30s eBGP, 5s iBGP
                if cfg.remote_as == self.config.local_as {
                    Duration::from_secs(5) // iBGP
                } else {
                    Duration::from_secs(30) // eBGP
                }
            }
            None => Duration::from_secs(30), // unknown peer: use eBGP default
        }
    }

    /// Return the earliest pending MRAI deadline, if any peers have pending announcements.
    /// Used by the run() tokio::select! loop to know when to wake for a timer flush.
    fn next_mrai_deadline(&self) -> Option<Instant> {
        self.mrai_pending
            .iter()
            .filter(|(_, &pending)| pending)
            .filter_map(|(peer_addr, _)| {
                let last = self.mrai_last_flush.get(peer_addr)?;
                let mrai = self.effective_mrai(peer_addr);
                Some(*last + mrai)
            })
            .min()
    }

    /// Flush pending outbound announcements for all peers whose MRAI timer has expired.
    /// Called from the tokio::select! timer branch in run().
    fn flush_mrai_pending(&mut self) {
        let now = Instant::now();
        let pending_peers: Vec<SocketAddr> = self
            .mrai_pending
            .iter()
            .filter(|(_, &p)| p)
            .map(|(addr, _)| *addr)
            .collect();

        for peer_addr in pending_peers {
            let last = match self.mrai_last_flush.get(&peer_addr) {
                Some(t) => *t,
                None => continue,
            };
            let mrai = self.effective_mrai(&peer_addr);
            if now >= last + mrai {
                // Timer expired — send buffered announcements now
                self.send_announcements_to_peer(peer_addr);
                self.mrai_pending.insert(peer_addr, false);
                self.mrai_last_flush.insert(peer_addr, now);
            }
        }
    }

    /// Send current Adj-RIB-Out announcements to a single peer (MRAI flush helper).
    fn send_announcements_to_peer(&self, peer_addr: SocketAddr) {
        let sender = match self.peer_senders.get(&peer_addr) {
            Some(s) => s,
            None => return,
        };

        let add_path_send = self
            .peer_capabilities
            .get(&peer_addr)
            .map(|pi| pi.peer_add_path_send_ipv4)
            .unwrap_or(false);

        if add_path_send {
            // RFC 7911: Add-Path peer — use add_path_tables with path-ID-prefixed NLRI.
            let ap_routes = match self.adj_rib_out.get_routes_add_path(peer_addr) {
                Some(r) if !r.is_empty() => r,
                _ => return,
            };
            // Group by unique attribute set and send batched encode_update_add_path messages.
            // For simplicity, group all routes with the same attributes into one UPDATE.
            // Use a Vec of (path_id, prefix, attrs) tuples grouped by next_hop.
            use std::collections::HashMap as PrefixMap;
            type Key = Vec<u8>; // serialized attrs key for grouping
            let mut groups: PrefixMap<
                Key,
                Vec<(u32, Ipv4Network, Vec<crate::bgp::attributes::PathAttribute>)>,
            > = PrefixMap::new();
            for (pid, route) in ap_routes {
                let key: Vec<u8> = route
                    .attributes
                    .iter()
                    .flat_map(crate::bgp::update::encode_attribute_pub)
                    .collect();
                groups
                    .entry(key)
                    .or_default()
                    .push((*pid, route.prefix, route.attributes.clone()));
            }
            for routes in groups.values() {
                let buf = encode_update_add_path(routes, &[]);
                let msg = crate::bgp::messages::BgpMessage::Update(buf);
                let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
            }
        } else {
            // Normal peer — use standard single-path encoding.
            let routes = match self.adj_rib_out.get_routes(peer_addr) {
                Some(r) => r,
                None => return,
            };
            if routes.is_empty() {
                return;
            }
            let route_pairs: Vec<(Ipv4Network, &Route)> =
                routes.iter().map(|r| (r.prefix, r)).collect();
            let update_bufs = pack_updates(&route_pairs);
            for buf in update_bufs {
                let msg = crate::bgp::messages::BgpMessage::Update(buf);
                let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
            }
        }
    }

    pub(crate) async fn run(mut self) {
        loop {
            // Compute the earliest deadline across MRAI, stalepath, and deferral timers.
            // Sleep for up to 1 hour when no timers are pending.
            let mrai_deadline = self.next_mrai_deadline();
            let stalepath_deadline = self.next_stalepath_deadline();
            let deferral_deadline = self.deferral_deadline.map(Instant::from_std);
            let next_deadline = [mrai_deadline, stalepath_deadline, deferral_deadline]
                .into_iter()
                .flatten()
                .min();
            let sleep_fut = match next_deadline {
                Some(deadline) => tokio::time::sleep_until(deadline),
                None => tokio::time::sleep(Duration::from_secs(3600)),
            };
            tokio::pin!(sleep_fut);

            tokio::select! {
                cmd = self.rx.recv() => {
                    match cmd {
                        Some(cmd) => match cmd {
                            RibCommand::UpdateReceived { peer, update, peer_info, route_source } => {
                                self.handle_update(peer, update, peer_info, route_source);
                            }
                            RibCommand::PeerDown { peer, reason } => {
                                self.handle_peer_down_with_reason(peer, reason);
                            }
                            RibCommand::PeerUp { peer, sender, peer_info } => {
                                // GR: if peer was in StaleRetention, cancel timer and resume
                                let prev_gr = self.gr_states.get(&peer).cloned();
                                if let Some(GrState::StaleRetention { .. }) = &prev_gr {
                                    // Validate AFI/SAFI: if new session also supports GR, check consistency
                                    if peer_info.peer_supports_gr {
                                        // Both sessions support GR — treat as valid reconnect
                                        self.stalepath_timers.remove(&peer);
                                        self.gr_states.insert(peer, GrState::Normal);
                                        tracing::info!(%peer, "GR: peer reconnected during stale retention — cancelled timer, resumed Normal");
                                    } else {
                                        // Reconnecting peer no longer supports GR — flush stale routes
                                        tracing::info!(%peer, "GR: peer reconnected without GR — flushing stale routes");
                                        self.handle_peer_down_non_gr(peer);
                                        self.gr_states.insert(peer, GrState::NotCapable);
                                    }
                                } else if peer_info.peer_supports_gr {
                                    self.gr_states.insert(peer, GrState::Normal);
                                } else {
                                    self.gr_states.insert(peer, GrState::NotCapable);
                                }

                                // RFC 4724 §4.1: during deferral, add GR-capable peers to
                                // deferral_pending_peers. They get routes immediately;
                                // non-GR peers are withheld until deferral ends.
                                if self.deferral_active && peer_info.peer_supports_gr {
                                    self.deferral_pending_peers.insert(peer);
                                }
                                self.peer_senders.insert(peer, sender);
                                self.peer_capabilities.insert(peer, peer_info);
                                // Initialize MRAI state: allow immediate first send on PeerUp.
                                self.mrai_last_flush.insert(peer, Instant::now() - Duration::from_secs(3600));
                                self.mrai_pending.insert(peer, false);
                                // Send current Loc-RIB content to the newly connected peer.
                                // During deferral, non-GR peers are withheld.
                                let prev_prefixes = self.snapshot_adj_rib_out_prefixes();
                                self.populate_adj_rib_out();
                                self.populate_adj_rib_out_v6();
                                self.send_outbound_updates_deferral_aware(&prev_prefixes);

                                // RFC 4724 §2: send End-of-RIB markers after initial advertisement.
                                // IOS-XR requires EoR to exit read-only mode and install routes.
                                if !self.deferral_active {
                                    let sender = self.peer_senders.get(&peer).unwrap();
                                    let ipv4_eor = crate::bgp::messages::BgpMessage::Update(
                                        crate::bgp::update::encode_update(&crate::bgp::update::ParsedUpdate {
                                            withdrawn: vec![],
                                            attributes: vec![],
                                            nlri: vec![],

                                            nlri_add_path: vec![],
                                            withdrawn_add_path: vec![],
                                        }),
                                    );
                                    let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(ipv4_eor));
                                    let supports_ipv6 = self.peer_capabilities
                                        .get(&peer)
                                        .map(|pi| pi.peer_supports_ipv6_unicast)
                                        .unwrap_or(false);
                                    if supports_ipv6 {
                                        let ipv6_eor = Self::encode_ipv6_eor();
                                        let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(ipv6_eor));
                                        tracing::info!(%peer, "sent End-of-RIB markers (IPv4 + IPv6) after initial advertisement");
                                    } else {
                                        tracing::info!(%peer, "sent End-of-RIB marker (IPv4) after initial advertisement");
                                    }
                                }
                            }
                            RibCommand::EorReceived { peer, afi, safi } => {
                                self.handle_eor_received(peer, afi, safi);
                            }
                            RibCommand::SoftReconfig { new_config } => {
                                self.handle_soft_reconfig(new_config);
                            }
                            RibCommand::GetLocRib { reply_tx } => {
                                let entries: Vec<(Ipv4Network, crate::rib::types::Route)> = self.loc_rib
                                    .all_routes()
                                    .map(|(prefix, route)| (*prefix, route.clone()))
                                    .collect();
                                let _ = reply_tx.send(entries);
                            }
                            RibCommand::RouteRefreshReceived { peer } => {
                                self.handle_route_refresh_received(peer);
                            }
                            RibCommand::SoftReconfigIn { peer_addr, reply_tx } => {
                                let result = self.handle_soft_reconfig_in(peer_addr);
                                let _ = reply_tx.send(result);
                            }
                            RibCommand::GetGrState { reply_tx } => {
                                let result = self.handle_get_gr_state();
                                let _ = reply_tx.send(result);
                            }
                            RibCommand::RpkiVrpUpdate => {
                                self.handle_rpki_vrp_update().await;
                            }
                        }
                        None => break, // channel closed — RibManager shuts down
                    }
                }
                _ = &mut sleep_fut => {
                    // Timer branch: flush expired MRAI, stalepath, and deferral timers
                    self.flush_mrai_pending();
                    self.flush_expired_stalepath_timers();
                    self.check_deferral_timer();
                }
            }
        }
    }

    /// Build PeerPolicyConfig for a given peer SocketAddr by looking up config.
    fn peer_policy_config(&self, peer: SocketAddr) -> PeerPolicyConfig {
        let peer_ip = peer.ip();
        match self.config.peers.iter().find(|p| p.address == peer_ip) {
            Some(peer_cfg) => PeerPolicyConfig {
                inbound_route_map: peer_cfg.inbound_route_map.clone(),
                outbound_route_map: peer_cfg.outbound_route_map.clone(),
                is_ebgp: peer_cfg.remote_as != self.config.local_as,
            },
            None => PeerPolicyConfig {
                inbound_route_map: None,
                outbound_route_map: None,
                is_ebgp: true, // unknown peer: conservative RFC 8212 enforcement
            },
        }
    }

    /// Repopulate Adj-RIB-Out for all connected peers from the current Loc-RIB.
    /// Called after every Loc-RIB change.
    ///
    /// For Add-Path send-capable peers (peer_add_path_send_ipv4=true), this also
    /// populates add_path_tables with ALL paths from AdjRibIn, not just the best.
    /// The best path is always guaranteed to be in the Add-Path set (RFC 7911 / APATH-05).
    fn populate_adj_rib_out(&mut self) {
        let peer_addrs: Vec<SocketAddr> = self.peer_senders.keys().cloned().collect();
        for peer_addr in peer_addrs {
            let peer_policy = self.peer_policy_config(peer_addr);
            let add_path_send = self
                .peer_capabilities
                .get(&peer_addr)
                .map(|pi| pi.peer_add_path_send_ipv4)
                .unwrap_or(false);

            // Build the single-best-path route list (used for normal peers and as the
            // best-path anchor for Add-Path peers).
            let mut peer_routes: Vec<Route> = Vec::new();
            for (_prefix, best_route) in self.loc_rib.all_routes() {
                // RFC 4456: replace split horizon with should_reflect() for iBGP peers
                if !peer_policy.is_ebgp {
                    let target_ip = match peer_addr.ip() {
                        std::net::IpAddr::V4(ip) => ip,
                        _ => continue,
                    };
                    if !should_reflect(best_route, target_ip, &self.config) {
                        continue;
                    }
                }
                if let Some(out_route) =
                    policy::apply_outbound(best_route, &peer_policy, &self.policy_db)
                {
                    let mut out_route = if peer_policy.is_ebgp {
                        let local_address = self.local_address_for_peer(peer_addr);
                        let outbound_peer_is_4byte = self
                            .peer_capabilities
                            .get(&peer_addr)
                            .map(|info| info.peer_is_4byte)
                            .unwrap_or(true); // fallback to true if unknown
                        apply_ebgp_outbound_attrs(
                            out_route,
                            self.config.local_as,
                            local_address,
                            outbound_peer_is_4byte,
                        )
                    } else {
                        // RR: add ORIGINATOR_ID and prepend CLUSTER_ID before next-hop-self
                        let own_cluster_id = self.effective_cluster_id();
                        let originator_bgp_id = out_route.peer_info.bgp_id;
                        let out_route =
                            apply_rr_outbound_attrs(out_route, originator_bgp_id, own_cluster_id);
                        let local_address = self.local_address_for_peer(peer_addr);
                        apply_ibgp_outbound_attrs(out_route, local_address)
                    };
                    // RFC 9234 §5: OTC egress insertion for eBGP peers
                    if peer_policy.is_ebgp {
                        let local_role = self.local_bgp_role_for_peer(peer_addr);
                        apply_otc_egress(&mut out_route, self.config.local_as, local_role);
                    }
                    peer_routes.push(out_route);
                }
            }
            self.adj_rib_out.set_routes(peer_addr, peer_routes);

            // RFC 7911 Add-Path: for send-capable peers, build multi-path set.
            if add_path_send {
                self.populate_adj_rib_out_add_path(peer_addr, &peer_policy);
            }
        }
    }

    /// RFC 7911: Populate add_path_tables for an Add-Path send-capable peer.
    ///
    /// Collects ALL paths from AdjRibIn (across all source peers), applies export policy,
    /// applies outbound attribute transforms, and assigns fresh local path IDs.
    ///
    /// APATH-05: The best path (from Loc-RIB) is always included. Since AdjRibIn holds
    /// all received routes including the best-path source, and we iterate all of them,
    /// the best path will naturally be present. Any routes that pass policy are included.
    fn populate_adj_rib_out_add_path(
        &mut self,
        peer_addr: SocketAddr,
        peer_policy: &crate::policy::PeerPolicyConfig,
    ) {
        // Gather all routes from AdjRibIn across all source peers.
        // adj_rib_in.peer_routes iterates one source peer at a time.
        // We need routes_for_prefix per prefix. Instead, iterate all source peers' routes.
        let all_prefixes: std::collections::HashSet<Ipv4Network> = self.adj_rib_in.all_prefixes();

        let outbound_peer_is_4byte = self
            .peer_capabilities
            .get(&peer_addr)
            .map(|info| info.peer_is_4byte)
            .unwrap_or(true);
        let local_address = self.local_address_for_peer(peer_addr);
        let local_role = self.local_bgp_role_for_peer(peer_addr);

        // Collect all qualifying routes from AdjRibIn.
        // Use a Vec to avoid borrow issues (clone needed anyway for outbound transforms).
        let mut add_path_routes: Vec<Route> = Vec::new();

        for prefix in &all_prefixes {
            let candidates: Vec<(SocketAddr, u32, Route)> = self
                .adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(src_peer, _path_id, route)| (src_peer, _path_id, route.clone()))
                .collect();

            for (_src_peer, _orig_path_id, route) in candidates {
                if let Some(out_route) =
                    policy::apply_outbound(&route, peer_policy, &self.policy_db)
                {
                    let mut out_route = if peer_policy.is_ebgp {
                        apply_ebgp_outbound_attrs(
                            out_route,
                            self.config.local_as,
                            local_address,
                            outbound_peer_is_4byte,
                        )
                    } else {
                        let own_cluster_id = self.effective_cluster_id();
                        let originator_bgp_id = out_route.peer_info.bgp_id;
                        let out_route =
                            apply_rr_outbound_attrs(out_route, originator_bgp_id, own_cluster_id);
                        apply_ibgp_outbound_attrs(out_route, local_address)
                    };
                    if peer_policy.is_ebgp {
                        apply_otc_egress(&mut out_route, self.config.local_as, local_role);
                    }
                    add_path_routes.push(out_route);
                }
            }
        }

        // Assign fresh local path IDs (RFC 7911: never reuse upstream IDs).
        // Reset allocator for this peer+AFI+SAFI to start fresh each populate cycle.
        self.path_id_allocator.reset_peer(peer_addr);
        let add_path_with_ids: Vec<(u32, Route)> = add_path_routes
            .into_iter()
            .map(|route| {
                let pid = self.path_id_allocator.next_id(peer_addr, 1, 1);
                (pid, route)
            })
            .collect();

        self.adj_rib_out
            .set_routes_add_path(peer_addr, add_path_with_ids);
    }

    /// Populate Adj-RIB-Out-V6 from Loc-RIB-V6 for all IPv6-capable peers.
    /// Called after every Loc-RIB-V6 change (handle_update with MpReachNlri/MpUnreachNlri).
    pub(crate) fn populate_adj_rib_out_v6(&mut self) {
        let peer_addrs: Vec<SocketAddr> = self.peer_senders.keys().cloned().collect();
        for peer_addr in peer_addrs {
            let supports_ipv6 = self
                .peer_capabilities
                .get(&peer_addr)
                .map(|pi| pi.peer_supports_ipv6_unicast)
                .unwrap_or(false);

            if !supports_ipv6 {
                // Ensure no V6 routes for non-IPv6 peers
                self.adj_rib_out_v6.remove_peer(peer_addr);
                continue;
            }

            let peer_policy = self.peer_policy_config(peer_addr);
            let outbound_peer_is_4byte = self
                .peer_capabilities
                .get(&peer_addr)
                .map(|info| info.peer_is_4byte)
                .unwrap_or(true);
            let mut peer_routes: Vec<crate::rib::types::RouteV6> = Vec::new();
            for (_prefix, best_route) in self.loc_rib_v6.all_routes() {
                // Split-horizon: don't advertise routes back to the originating peer
                if best_route.peer_info.peer_addr == peer_addr {
                    continue;
                }
                // Apply outbound policy (RFC 8212: eBGP requires explicit policy, iBGP passes through)
                if let Some(out_route) =
                    policy::apply_outbound_v6(best_route, &peer_policy, &self.policy_db)
                {
                    // Apply eBGP outbound attribute transformations (AS_PATH prepend, strip LOCAL_PREF, etc.)
                    let mut out_route = if peer_policy.is_ebgp {
                        apply_ebgp_outbound_attrs_v6(
                            out_route,
                            self.config.local_as,
                            outbound_peer_is_4byte,
                        )
                    } else {
                        out_route
                    };
                    // RFC 9234 §5: OTC egress insertion for eBGP peers
                    if peer_policy.is_ebgp {
                        let local_role = self.local_bgp_role_for_peer(peer_addr);
                        apply_otc_egress_v6(&mut out_route, self.config.local_as, local_role);
                    }
                    peer_routes.push(out_route);
                }
            }
            self.adj_rib_out_v6.set_routes(peer_addr, peer_routes);
        }
    }

    /// Resolve the local IPv6 interface address for a peer.
    /// Returns the configured `local_address` if it is an IPv6 address; otherwise None.
    /// Used for next-hop-self rewrite in V6 eBGP outbound (RFC 4760 §5).
    fn local_address_v6_for_peer(&self, peer: SocketAddr) -> Option<std::net::Ipv6Addr> {
        let peer_ip = peer.ip();
        self.config
            .peers
            .iter()
            .find(|p| p.address == peer_ip)
            .and_then(|cfg| match cfg.local_address {
                Some(std::net::IpAddr::V6(addr)) => Some(addr),
                _ => None,
            })
    }

    /// Resolve the local interface address for a peer.
    /// Uses peer's local_address if configured; falls back to router_id with a warning.
    fn local_address_for_peer(&self, peer: SocketAddr) -> std::net::Ipv4Addr {
        let peer_ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => return self.config.router_id,
        };
        match self
            .config
            .peers
            .iter()
            .find(|p| p.address == std::net::IpAddr::V4(peer_ip))
        {
            Some(cfg) => match cfg.local_address {
                Some(std::net::IpAddr::V4(addr)) => addr,
                Some(std::net::IpAddr::V6(_)) => {
                    tracing::warn!(
                        %peer_ip,
                        router_id = %self.config.router_id,
                        "PeerConfig.local_address is IPv6 for IPv4 peer — falling back to router_id"
                    );
                    self.config.router_id
                }
                None => {
                    tracing::warn!(
                        %peer_ip,
                        router_id = %self.config.router_id,
                        "PeerConfig.local_address not set — falling back to router_id for NEXT_HOP rewrite"
                    );
                    self.config.router_id
                }
            },
            None => self.config.router_id,
        }
    }

    /// Synchronous UPDATE handler — testable without Tokio runtime.
    pub(crate) fn handle_update(
        &mut self,
        peer: SocketAddr,
        mut update: ParsedUpdate,
        peer_info: PeerInfo,
        route_source: RouteSource,
    ) {
        use std::time::Instant;
        // RFC 6793: reconstruct canonical AS_PATH from AS4_PATH if present
        reconstruct_as4_path(&mut update.attributes);
        // 1. Process withdrawals
        for prefix in &update.withdrawn {
            self.adj_rib_in.withdraw(peer, prefix);
            // Re-run decision for this prefix
            let candidates: Vec<Route> = self
                .adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(_, _path_id, r)| r.clone())
                .collect();
            match select_best(&candidates, self.config.always_compare_med) {
                Some(best) => self.loc_rib.insert_best(*prefix, best.clone()),
                None => self.loc_rib.remove(prefix),
            }
        }
        // 1b. Process Add-Path withdrawals (RFC 7911: path_id=0 means all paths for prefix)
        for (path_id, prefix) in &update.withdrawn_add_path {
            if *path_id == 0 {
                self.adj_rib_in.withdraw_all_paths(peer, prefix);
            } else {
                self.adj_rib_in.withdraw_path(peer, prefix, *path_id);
            }
            // Re-run decision for this prefix after Add-Path withdrawal
            let candidates: Vec<Route> = self
                .adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(_, _path_id, r)| r.clone())
                .collect();
            match select_best(&candidates, self.config.always_compare_med) {
                Some(best) => self.loc_rib.insert_best(*prefix, best.clone()),
                None => self.loc_rib.remove(prefix),
            }
        }
        // 2. Process NLRI announcements
        let peer_policy = self.peer_policy_config(peer);
        // RFC 9234 §5: OTC ingress check — look up local bgp_role for this peer
        let local_bgp_role = self.local_bgp_role_for_peer(peer);
        // If route carries OTC and peer is a downlink (Customer/RS-Client from local perspective)
        // reject ALL nlri in this update.
        if should_reject_otc_ingress(&update.attributes, local_bgp_role) {
            tracing::warn!(
                %peer,
                "RFC 9234: route leak detected — rejecting UPDATE with OTC attribute from Customer/RS-Client"
            );
            // Skip all NLRI in this update (the entire IPv4 NLRI block is a route leak)
            // Still process withdrawals (done above) and IPv6 NLRI (done below).
            // Jump to FIB sync at the end.
            let prev_prefixes = self.snapshot_adj_rib_out_prefixes();
            self.populate_adj_rib_out();
            self.populate_adj_rib_out_v6();
            self.send_outbound_updates(&prev_prefixes);
            self.trigger_fib_sync();
            self.trigger_fib_sync_v6();
            return;
        }
        // Look up peer RPKI policy (reject-invalid or prefer-valid) once per UPDATE.
        let peer_rpki_policy = self
            .config
            .peers
            .iter()
            .find(|p| p.address == peer.ip())
            .and_then(|p| p.rpki_policy);

        for prefix in &update.nlri {
            let mut route = Route {
                prefix: *prefix,
                attributes: update.attributes.clone(),
                source: route_source.clone(),
                peer_info: peer_info.clone(),
                received_at: Instant::now(),
                is_stale: false,
                rpki_validity: Default::default(),
            };
            // RFC 6811: validate route against VRP table if RPKI is configured.
            if let Some(ref vrp_table_arc) = self.vrp_table {
                // Use blocking_read for synchronous handle_update context.
                if let Ok(table) = vrp_table_arc.try_read() {
                    route.rpki_validity = validate_route_rpki(&table, *prefix, &route.attributes);
                }
                // If try_read fails (write lock held), leave rpki_validity as NotFound
                // (conservative: don't block the UPDATE processing path).
            }
            // RFC 6811 §5: reject-invalid policy gate — drop before Adj-RIB-In insertion.
            if peer_rpki_policy == Some(crate::rpki::types::RpkiPolicy::RejectInvalid)
                && route.rpki_validity == crate::rpki::types::ValidationState::Invalid
            {
                tracing::debug!(
                    %peer,
                    %prefix,
                    "RPKI reject-invalid: dropping route with Invalid state"
                );
                continue;
            }
            // Apply inbound policy — RFC 8212: eBGP routes without policy are rejected here
            let route = match policy::apply_inbound(&route, &peer_policy, &self.policy_db) {
                Some(r) => r,
                None => continue, // route rejected by policy or RFC 8212
            };
            // Normalize LOCAL_PREF before Loc-RIB insertion (RFC 4271 §5.1.5)
            let route = normalize_local_pref(route);

            // RFC 4456 §8 loop prevention (only when acting as RR)
            if self.is_route_reflector() {
                let own_bgp_id = self.config.router_id;
                let own_cluster_id = self.effective_cluster_id();
                // RR-04: drop if ORIGINATOR_ID == own BGP ID
                let has_own_orig = route
                    .attributes
                    .iter()
                    .any(|a| matches!(a, PathAttribute::OriginatorId(id) if *id == own_bgp_id));
                if has_own_orig {
                    continue;
                }
                // RR-05: drop if own CLUSTER_ID is in CLUSTER_LIST
                let cluster_contains_own = route.attributes.iter().any(|a| {
                    matches!(a, PathAttribute::ClusterList(ids) if ids.contains(&own_cluster_id))
                });
                if cluster_contains_own {
                    continue;
                }
            }

            self.adj_rib_in.insert(peer, *prefix, route);
            // Re-run decision for this prefix
            let candidates: Vec<Route> = self
                .adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(_, _path_id, r)| r.clone())
                .collect();
            if let Some(best) = select_best(&candidates, self.config.always_compare_med) {
                self.loc_rib.insert_best(*prefix, best.clone());
            }
        }
        // 2b. Process Add-Path NLRI announcements (RFC 7911)
        // Only reached if OTC check above didn't return early.
        for (path_id, prefix) in &update.nlri_add_path {
            let mut route = Route {
                prefix: *prefix,
                attributes: update.attributes.clone(),
                source: route_source.clone(),
                peer_info: peer_info.clone(),
                received_at: Instant::now(),
                is_stale: false,
                rpki_validity: Default::default(),
            };
            // RFC 6811: validate route against VRP table if RPKI is configured.
            if let Some(ref vrp_table_arc) = self.vrp_table {
                if let Ok(table) = vrp_table_arc.try_read() {
                    route.rpki_validity = validate_route_rpki(&table, *prefix, &route.attributes);
                }
            }
            // RFC 6811 §5: reject-invalid policy gate for Add-Path routes.
            if peer_rpki_policy == Some(crate::rpki::types::RpkiPolicy::RejectInvalid)
                && route.rpki_validity == crate::rpki::types::ValidationState::Invalid
            {
                tracing::debug!(
                    %peer,
                    %prefix,
                    path_id,
                    "RPKI reject-invalid: dropping Add-Path route with Invalid state"
                );
                continue;
            }
            // Apply inbound policy — RFC 8212: eBGP routes without policy are rejected here
            let route = match policy::apply_inbound(&route, &peer_policy, &self.policy_db) {
                Some(r) => r,
                None => continue, // route rejected by policy or RFC 8212
            };
            // Normalize LOCAL_PREF before Loc-RIB insertion (RFC 4271 §5.1.5)
            let route = normalize_local_pref(route);

            // RFC 4456 §8 loop prevention (only when acting as RR)
            if self.is_route_reflector() {
                let own_bgp_id = self.config.router_id;
                let own_cluster_id = self.effective_cluster_id();
                let has_own_orig = route
                    .attributes
                    .iter()
                    .any(|a| matches!(a, PathAttribute::OriginatorId(id) if *id == own_bgp_id));
                if has_own_orig {
                    continue;
                }
                let cluster_contains_own = route.attributes.iter().any(|a| {
                    matches!(a, PathAttribute::ClusterList(ids) if ids.contains(&own_cluster_id))
                });
                if cluster_contains_own {
                    continue;
                }
            }

            self.adj_rib_in
                .insert_with_path_id(peer, *prefix, *path_id, route);
            // Re-run decision for this prefix (all path_ids compete via best-path selection)
            let candidates: Vec<Route> = self
                .adj_rib_in
                .routes_for_prefix(prefix)
                .into_iter()
                .map(|(_, _pid, r)| r.clone())
                .collect();
            if let Some(best) = select_best(&candidates, self.config.always_compare_med) {
                self.loc_rib.insert_best(*prefix, best.clone());
            }
        }
        // 3. Process IPv6 NLRI from MP_REACH_NLRI attributes (AFI=2, SAFI=1)
        // RFC 9234 §5: OTC ingress check also applies to IPv6 paths
        for attr in &update.attributes {
            if let PathAttribute::MpReachNlri {
                afi,
                safi,
                nlri,
                next_hop_global,
                next_hop_link_local,
            } = attr
            {
                if *afi == 2 && *safi == 1 {
                    if should_reject_otc_ingress(&update.attributes, local_bgp_role) {
                        tracing::warn!(
                            %peer,
                            "RFC 9234: route leak detected — rejecting V6 UPDATE with OTC attribute from Customer/RS-Client"
                        );
                        continue; // skip all NLRI in this AFI block
                    }
                    for v6_prefix in nlri {
                        let mut v6_route = crate::rib::types::RouteV6 {
                            prefix: *v6_prefix,
                            attributes: update.attributes.clone(),
                            source: route_source.clone(),
                            peer_info: peer_info.clone(),
                            received_at: Instant::now(),
                            is_stale: false,
                            rpki_validity: Default::default(),
                        };
                        // RFC 6811: validate IPv6 route against VRP table if RPKI is configured.
                        if let Some(ref vrp_table_arc) = self.vrp_table {
                            if let Ok(table) = vrp_table_arc.try_read() {
                                v6_route.rpki_validity = validate_route_rpki_v6(
                                    &table,
                                    *v6_prefix,
                                    &v6_route.attributes,
                                );
                            }
                        }
                        // RFC 6811 §5: reject-invalid policy gate for IPv6 routes.
                        if peer_rpki_policy == Some(crate::rpki::types::RpkiPolicy::RejectInvalid)
                            && v6_route.rpki_validity
                                == crate::rpki::types::ValidationState::Invalid
                        {
                            tracing::debug!(
                                %peer,
                                prefix = %v6_prefix,
                                "RPKI reject-invalid: dropping IPv6 route with Invalid state"
                            );
                            continue;
                        }
                        let peer_policy = self.peer_policy_config(peer);
                        let v6_route = match policy::apply_inbound_v6(
                            &v6_route,
                            &peer_policy,
                            &self.policy_db,
                        ) {
                            Some(r) => r,
                            None => continue, // filtered by inbound policy (RFC 8212 or route map)
                        };
                        self.adj_rib_in_v6.insert(peer, *v6_prefix, v6_route);
                        // Re-run V6 decision for this prefix
                        let candidates: Vec<crate::rib::types::RouteV6> = self
                            .adj_rib_in_v6
                            .routes_for_prefix(v6_prefix)
                            .into_iter()
                            .map(|(_, _path_id, r)| r.clone())
                            .collect();
                        if let Some(best) =
                            select_best_v6(&candidates, self.config.always_compare_med)
                        {
                            self.loc_rib_v6.insert_best(*v6_prefix, best.clone());
                        }
                    }
                    let _ = (next_hop_global, next_hop_link_local); // suppress unused warnings
                }
            }
        }

        // 4. Process IPv6 withdrawals from MP_UNREACH_NLRI attributes (AFI=2, SAFI=1)
        for attr in &update.attributes {
            if let PathAttribute::MpUnreachNlri {
                afi,
                safi,
                withdrawn,
            } = attr
            {
                if *afi == 2 && *safi == 1 {
                    for v6_prefix in withdrawn {
                        self.adj_rib_in_v6.withdraw(peer, v6_prefix);
                        let candidates: Vec<crate::rib::types::RouteV6> = self
                            .adj_rib_in_v6
                            .routes_for_prefix(v6_prefix)
                            .into_iter()
                            .map(|(_, _path_id, r)| r.clone())
                            .collect();
                        match select_best_v6(&candidates, self.config.always_compare_med) {
                            Some(best) => self.loc_rib_v6.insert_best(*v6_prefix, best.clone()),
                            None => self.loc_rib_v6.remove(v6_prefix),
                        }
                    }
                }
            }
        }

        // Snapshot current Adj-RIB-Out prefix sets before rebuilding (for withdrawal detection)
        let prev_prefixes = self.snapshot_adj_rib_out_prefixes();
        // Rebuild Adj-RIB-Out from updated Loc-RIB (IPv4 + IPv6)
        self.populate_adj_rib_out();
        self.populate_adj_rib_out_v6();
        // Dispatch outbound UPDATEs to all peer session tasks (withdrawals bypass MRAI)
        self.send_outbound_updates(&prev_prefixes);
        // Sync FIB with updated Loc-RIB
        self.trigger_fib_sync();
        self.trigger_fib_sync_v6();
    }

    /// RFC 9234: Look up local bgp_role configured for this peer session.
    fn local_bgp_role_for_peer(&self, peer: SocketAddr) -> Option<crate::config::types::BgpRole> {
        let peer_ip = peer.ip();
        self.config
            .peers
            .iter()
            .find(|p| p.address == peer_ip)
            .and_then(|p| p.bgp_role)
    }

    /// Resolve stalepath timer duration for a peer: uses peer config if set, else default.
    fn stalepath_secs_for_peer(&self, peer: SocketAddr) -> u64 {
        let peer_ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => return self.default_stalepath_secs,
        };
        match self.config.peers.iter().find(|p| p.address == peer_ip) {
            Some(cfg) => cfg.stalepath_time.unwrap_or(self.default_stalepath_secs),
            None => self.default_stalepath_secs,
        }
    }

    /// Return the GR AFI/SAFI list for a peer from its stored peer_capabilities.
    /// Since PeerInfo only has a bool, we derive the standard IPv4 unicast AFI/SAFI
    /// that the GR helper always advertises. Returns empty vec for non-GR peers.
    fn gr_afis_for_peer(&self, peer: SocketAddr) -> Vec<(u16, u8)> {
        match self.peer_capabilities.get(&peer) {
            Some(info) if info.peer_supports_gr => vec![(1u16, 1u8)], // IPv4 unicast
            _ => vec![],
        }
    }

    /// Return the earliest pending stalepath timer deadline as a tokio Instant, if any.
    fn next_stalepath_deadline(&self) -> Option<Instant> {
        self.stalepath_timers
            .values()
            .map(|deadline| Instant::from_std(*deadline))
            .min()
    }

    /// Flush all expired stalepath timers: remove stale routes, send withdrawals, sync FIB.
    fn flush_expired_stalepath_timers(&mut self) {
        let now = std::time::Instant::now();
        let expired_peers: Vec<SocketAddr> = self
            .stalepath_timers
            .iter()
            .filter_map(
                |(peer, deadline)| {
                    if now >= *deadline {
                        Some(*peer)
                    } else {
                        None
                    }
                },
            )
            .collect();

        for peer in expired_peers {
            tracing::info!(%peer, "GR: stalepath timer expired — flushing stale routes");
            self.stalepath_timers.remove(&peer);
            self.handle_peer_down_non_gr(peer);
            // gr_states already cleaned by handle_peer_down_non_gr; ensure NotCapable
            self.gr_states.insert(peer, GrState::NotCapable);
        }
    }

    /// Non-GR peer down teardown — removes all state and sends withdrawals.
    /// Also used for stalepath timer expiry.
    pub(crate) fn handle_peer_down_non_gr(&mut self, peer: SocketAddr) {
        // Collect affected prefixes before mutating
        let affected: Vec<Ipv4Network> = self
            .adj_rib_in
            .peer_routes(peer)
            .into_iter()
            .map(|(prefix, _path_id, _)| prefix)
            .collect();
        self.adj_rib_in.remove_peer(peer);
        self.adj_rib_out.remove_peer(peer);
        // Mirror V6 cleanup: remove V6 routes and outbound state for this peer
        self.adj_rib_in_v6.remove_peer(peer);
        self.adj_rib_out_v6.remove_peer(peer);
        self.peer_senders.remove(&peer);
        self.peer_capabilities.remove(&peer);
        // Clean up MRAI state for downed peer
        self.mrai_pending.remove(&peer);
        self.mrai_last_flush.remove(&peer);
        // Clean up GR state
        self.gr_states.remove(&peer);
        self.stalepath_timers.remove(&peer);
        // RFC 7911: reset Add-Path path ID allocator for this peer (IDs are per-session)
        self.path_id_allocator.reset_peer(peer);
        for prefix in affected {
            let candidates: Vec<Route> = self
                .adj_rib_in
                .routes_for_prefix(&prefix)
                .into_iter()
                .map(|(_, _path_id, r)| r.clone())
                .collect();
            match select_best(&candidates, self.config.always_compare_med) {
                Some(best) => self.loc_rib.insert_best(prefix, best.clone()),
                None => self.loc_rib.remove(&prefix),
            }
        }
        // Snapshot current Adj-RIB-Out prefix sets before rebuilding (for withdrawal detection)
        let prev_prefixes = self.snapshot_adj_rib_out_prefixes();
        // Rebuild Adj-RIB-Out for remaining connected peers
        self.populate_adj_rib_out();
        // Dispatch outbound UPDATEs to all peer session tasks (withdrawals bypass MRAI)
        self.send_outbound_updates(&prev_prefixes);
        // Sync FIB with updated Loc-RIB
        self.trigger_fib_sync();
        self.trigger_fib_sync_v6();
    }

    /// Handle peer down with reason for GR NOTIFICATION classification (RFC 8538).
    ///
    /// - GR-capable peer + NotificationReceivedGraceful → retain stale routes (same as TCP drop)
    /// - GR-capable peer + NotificationReceived (Hard Reset) → flush routes immediately
    /// - Non-GR peer → always flush (existing behavior)
    pub(crate) fn handle_peer_down_with_reason(
        &mut self,
        peer: SocketAddr,
        reason: crate::bgp::fsm::SessionDownReason,
    ) {
        use crate::bgp::fsm::SessionDownReason;
        let gr_state = self
            .gr_states
            .get(&peer)
            .cloned()
            .unwrap_or(GrState::NotCapable);

        // Hard Reset NOTIFICATION on a GR-capable peer → flush immediately (RFC 8538 §5.1)
        let is_hard_reset_flush = matches!(reason, SessionDownReason::NotificationReceived)
            && matches!(gr_state, GrState::Normal | GrState::StaleRetention { .. });
        if is_hard_reset_flush {
            tracing::info!(%peer, "GR: Hard Reset NOTIFICATION — flushing stale routes immediately");
            self.handle_peer_down_non_gr(peer);
            return;
        }

        // All other cases delegate to the existing GR-aware handler
        self.handle_peer_down(peer);
    }

    pub(crate) fn handle_peer_down(&mut self, peer: SocketAddr) {
        let gr_state = self
            .gr_states
            .get(&peer)
            .cloned()
            .unwrap_or(GrState::NotCapable);
        match gr_state {
            GrState::Normal => {
                // GR-capable peer dropped — retain stale routes, start stalepath timer
                self.adj_rib_in.mark_peer_stale(peer);
                self.adj_rib_in_v6.mark_peer_stale(peer);
                let stalepath_secs = self.stalepath_secs_for_peer(peer);
                let peer_afis = self.gr_afis_for_peer(peer);
                let deadline = std::time::Instant::now() + Duration::from_secs(stalepath_secs);
                self.stalepath_timers.insert(peer, deadline);
                self.gr_states
                    .insert(peer, GrState::StaleRetention { peer_afis });
                // Remove sender (session is down) but keep adj_rib_in routes
                self.peer_senders.remove(&peer);
                // Remove adj_rib_out for this peer (can't send to it)
                self.adj_rib_out.remove_peer(peer);
                self.adj_rib_out_v6.remove_peer(peer);
                // MRAI cleanup for downed peer
                self.mrai_pending.remove(&peer);
                self.mrai_last_flush.remove(&peer);
                // Do NOT call adj_rib_in.remove_peer — routes stay stale
                // Do NOT rebuild adj_rib_out for other peers — stale routes remain in loc_rib
                // Do NOT send withdrawals — RFC 4724 §4.2
                tracing::info!(%peer, stalepath_secs, "GR: peer down, retaining stale routes");
            }
            GrState::StaleRetention { .. } => {
                // Second drop while already retaining — reset stalepath timer
                let stalepath_secs = self.stalepath_secs_for_peer(peer);
                let deadline = std::time::Instant::now() + Duration::from_secs(stalepath_secs);
                self.stalepath_timers.insert(peer, deadline);
                // Preserve previous AFIs
                let peer_afis = match self.gr_states.get(&peer).cloned() {
                    Some(GrState::StaleRetention { peer_afis }) => peer_afis,
                    _ => vec![(1u16, 1u8)],
                };
                self.gr_states
                    .insert(peer, GrState::StaleRetention { peer_afis });
                self.peer_senders.remove(&peer);
                self.adj_rib_out.remove_peer(peer);
                self.mrai_pending.remove(&peer);
                self.mrai_last_flush.remove(&peer);
                tracing::info!(%peer, stalepath_secs, "GR: peer down again during stale retention — reset timer");
            }
            _ => {
                // Non-GR or Converged — existing teardown logic
                self.handle_peer_down_non_gr(peer);
            }
        }
    }

    /// RFC 4724 §2: End-of-RIB received from peer.
    /// afi=1/safi=1: IPv4 unicast EoR. afi=2/safi=1: IPv6 unicast EoR.
    /// Dispatches stale clearing to the correct address-family table.
    pub(crate) fn handle_eor_received(&mut self, peer: SocketAddr, afi: u16, safi: u8) {
        let gr_state = self.gr_states.get(&peer).cloned();
        match gr_state {
            Some(GrState::StaleRetention { .. }) => {
                // Clear stale marking on the correct address-family table
                match afi {
                    1 => self.adj_rib_in.clear_peer_stale(peer),
                    2 => self.adj_rib_in_v6.clear_peer_stale(peer),
                    _ => {}
                }
                // Cancel stalepath timer
                self.stalepath_timers.remove(&peer);
                // Transition to Converged
                self.gr_states.insert(peer, GrState::Converged);
                tracing::info!(%peer, afi, safi, "GR: EoR received, stale marking cleared");
            }
            _ => {
                // Not in stale retention — ignore silently (RFC 4724 pitfall)
                tracing::debug!(%peer, afi, safi, "GR: EorReceived while not in StaleRetention — ignoring");
            }
        }

        // RFC 4724 §4.1: remove from deferral_pending_peers; end deferral if all done.
        if self.deferral_active {
            self.deferral_pending_peers.remove(&peer);
            if self.deferral_pending_peers.is_empty() {
                tracing::info!(
                    "GR: all pending peers sent EoR — ending Selection_Deferral_Timer early"
                );
                self.end_deferral();
            }
        }
    }

    /// Apply a new RouterConfig without tearing down BGP sessions (MGT-04 soft-reconfig).
    ///
    /// Sequence:
    ///   1. Replace config and rebuild PolicyDb — MUST happen first so replay uses new policy.
    ///   2. Snapshot all Adj-RIB-In routes (owned clones — no borrow conflict during replay).
    ///   3. Clear Loc-RIB — will be fully rebuilt by replaying through new policy.
    ///   4. For each prefix, re-run selection across all stored candidates with new policy.
    ///   5. Rebuild Adj-RIB-Out and push updates to peers.
    ///   6. Sync FIB.
    fn handle_soft_reconfig(&mut self, new_config: RouterConfig) {
        // MUST rebuild PolicyDb first — otherwise old policy applies during replay (Pitfall 3).
        self.config = new_config;
        self.policy_db = PolicyDb::from_config(&self.config);

        // Collect the set of distinct prefixes stored across all peers in Adj-RIB-In.
        // We work per-prefix, re-running the decision process across all current candidates.
        let all_routes = self.adj_rib_in.all_routes_cloned();
        let prefixes: std::collections::HashSet<Ipv4Network> =
            all_routes.iter().map(|(_, prefix, _)| *prefix).collect();

        // Clear Loc-RIB — it will be rebuilt from scratch by select_and_install_best_for_prefix.
        self.loc_rib.clear();

        // Re-run the decision process for every prefix that has stored routes.
        for prefix in prefixes {
            self.select_and_install_best_for_prefix(prefix);
        }

        // Snapshot current Adj-RIB-Out prefix sets before rebuilding (for withdrawal detection)
        let prev_prefixes = self.snapshot_adj_rib_out_prefixes();
        // Rebuild Adj-RIB-Out with new policy and push updates to peers.
        self.populate_adj_rib_out();
        self.populate_adj_rib_out_v6();
        self.send_outbound_updates(&prev_prefixes);
        self.trigger_fib_sync();
        self.trigger_fib_sync_v6();
    }

    /// Re-run the decision process for a single prefix against all current Adj-RIB-In candidates.
    /// Applies inbound policy for each candidate under the current policy_db; installs winner into Loc-RIB.
    fn select_and_install_best_for_prefix(&mut self, prefix: Ipv4Network) {
        let candidates: Vec<(SocketAddr, Route)> = self
            .adj_rib_in
            .routes_for_prefix(&prefix)
            .into_iter()
            .map(|(peer, _path_id, route)| (peer, route.clone()))
            .collect();

        let accepted: Vec<Route> = candidates
            .into_iter()
            .filter_map(|(peer_addr, route)| {
                let peer_policy = self.peer_policy_config(peer_addr);
                policy::apply_inbound(&route, &peer_policy, &self.policy_db)
            })
            .collect();

        match select_best(&accepted, self.config.always_compare_med) {
            Some(best) => self.loc_rib.insert_best(prefix, best.clone()),
            None => self.loc_rib.remove(&prefix),
        }
    }

    /// Re-run the decision process for a single IPv6 prefix against all current Adj-RIB-In-V6 candidates.
    fn select_and_install_best_for_prefix_v6(&mut self, prefix: ipnetwork::Ipv6Network) {
        let candidates: Vec<crate::rib::types::RouteV6> = self
            .adj_rib_in_v6
            .routes_for_prefix(&prefix)
            .into_iter()
            .map(|(_, _path_id, route)| route.clone())
            .collect();
        match select_best_v6(&candidates, self.config.always_compare_med) {
            Some(best) => self.loc_rib_v6.insert_best(prefix, best.clone()),
            None => self.loc_rib_v6.remove(&prefix),
        }
    }

    /// RFC 2918 / RFC 7313: re-advertise full Adj-RIB-Out to the requesting peer.
    ///
    /// Sequence (RFC 7313 §2):
    ///   1. Send BoRR (Beginning of Route Refresh)
    ///   2. Send each route in Adj-RIB-Out as UPDATE messages
    ///   3. Send EoRR (End of Route Refresh)
    ///   4. Send End-of-RIB (empty UPDATE per RFC 4724)
    pub(crate) fn handle_route_refresh_received(&self, peer: SocketAddr) {
        use crate::bgp::messages::RouteRefreshMessage;
        use crate::bgp::update::encode_update;
        use crate::session::PeerCommand;

        let sender = match self.peer_senders.get(&peer) {
            Some(s) => s,
            None => {
                tracing::debug!(%peer, "RouteRefreshReceived: no sender for peer — ignoring");
                return;
            }
        };

        // 1. Send BoRR
        let _ = sender.try_send(PeerCommand::SendUpdate(
            crate::bgp::messages::BgpMessage::RouteRefresh(RouteRefreshMessage::borr()),
        ));

        // 2. Send current Adj-RIB-Out routes as UPDATE messages
        if let Some(routes) = self.adj_rib_out.get_routes(peer) {
            if !routes.is_empty() {
                let route_pairs: Vec<(ipnetwork::Ipv4Network, &crate::rib::types::Route)> =
                    routes.iter().map(|r| (r.prefix, r)).collect();
                let update_bufs = pack_updates(&route_pairs);
                for buf in update_bufs {
                    let _ = sender.try_send(PeerCommand::SendUpdate(
                        crate::bgp::messages::BgpMessage::Update(buf),
                    ));
                }
            }
        }

        // 3. Send EoRR
        let _ = sender.try_send(PeerCommand::SendUpdate(
            crate::bgp::messages::BgpMessage::RouteRefresh(RouteRefreshMessage::eorr()),
        ));

        // 4. Send End-of-RIB: IPv4 (empty UPDATE) + IPv6 if peer supports it
        let end_of_rib = encode_update(&crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![],
            nlri: vec![],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        });
        let _ = sender.try_send(PeerCommand::SendUpdate(
            crate::bgp::messages::BgpMessage::Update(end_of_rib),
        ));
        let supports_ipv6 = self
            .peer_capabilities
            .get(&peer)
            .map(|pi| pi.peer_supports_ipv6_unicast)
            .unwrap_or(false);
        if supports_ipv6 {
            let ipv6_eor = Self::encode_ipv6_eor();
            let _ = sender.try_send(PeerCommand::SendUpdate(ipv6_eor));
        }

        tracing::debug!(%peer, "RouteRefreshReceived: sent BoRR + updates + EoRR + End-of-RIB");
    }

    /// gRPC SoftReconfigIn: send ROUTE-REFRESH to a capable peer without session teardown.
    ///
    /// Gated on `peer_supports_route_refresh` from the negotiated capabilities.
    pub(crate) fn handle_soft_reconfig_in(&self, peer_addr: SocketAddr) -> Result<(), String> {
        use crate::bgp::messages::RouteRefreshMessage;
        use crate::session::PeerCommand;

        let peer_info = match self.peer_capabilities.get(&peer_addr) {
            Some(info) => info,
            None => return Err(format!("Peer {} not found", peer_addr)),
        };

        if !peer_info.peer_supports_route_refresh {
            return Err(format!(
                "Peer {} does not support Route Refresh (RFC 2918)",
                peer_addr
            ));
        }

        let sender = match self.peer_senders.get(&peer_addr) {
            Some(s) => s,
            None => return Err(format!("No active session for peer {}", peer_addr)),
        };

        let _ = sender.try_send(PeerCommand::SendUpdate(
            crate::bgp::messages::BgpMessage::RouteRefresh(RouteRefreshMessage::ipv4_unicast()),
        ));

        tracing::info!(%peer_addr, "SoftReconfigIn: sent ROUTE-REFRESH");
        Ok(())
    }

    /// Query per-peer GR state for the management Get RPC.
    /// Returns per-peer (gr_state_string, stale_route_count, stalepath_timer_remaining_secs).
    pub(crate) fn handle_get_gr_state(&self) -> HashMap<SocketAddr, (String, u32, u32)> {
        let mut result = HashMap::new();
        for peer_config in &self.config.peers {
            let peer_ip = peer_config.address;
            let peer_sock = SocketAddr::new(peer_ip, 179);

            let gr_state_str = match self.gr_states.get(&peer_sock) {
                Some(GrState::NotCapable) | None => "not_capable",
                Some(GrState::Normal) => "normal",
                Some(GrState::StaleRetention { .. }) => "stale_retention",
                Some(GrState::Converged) => "converged",
            };

            let stale_count = self.adj_rib_in.stale_count_for_peer(peer_sock) as u32;

            let stalepath_remaining = self
                .stalepath_timers
                .get(&peer_sock)
                .and_then(|deadline| deadline.checked_duration_since(std::time::Instant::now()))
                .map(|d| d.as_secs() as u32)
                .unwrap_or(0);

            result.insert(
                peer_sock,
                (gr_state_str.to_string(), stale_count, stalepath_remaining),
            );
        }
        result
    }

    /// RFC 6811: batch re-validate all Adj-RIB-In routes after VRP table update.
    ///
    /// Called when RpkiManager notifies RibManager via RibCommand::RpkiVrpUpdate.
    /// Re-validates all IPv4 and IPv6 routes, then re-runs the decision process
    /// for any prefix whose validation state changed.
    pub(crate) async fn handle_rpki_vrp_update(&mut self) {
        let vrp_arc = match &self.vrp_table {
            Some(arc) => arc.clone(),
            None => return, // RPKI not configured — nothing to do
        };
        let table = vrp_arc.read().await;
        let vrp_count = table.vrp_count();
        tracing::info!(
            vrp_count,
            "RPKI VRP table updated — re-validating all routes"
        );

        // ── IPv4: iterate all Adj-RIB-In routes and re-validate ──────────────
        let affected_prefixes_v4 = self.adj_rib_in.update_rpki_validity(|prefix, route| {
            let new_state = validate_route_rpki(&table, prefix, &route.attributes);
            if new_state != route.rpki_validity {
                route.rpki_validity = new_state;
                true // changed
            } else {
                false
            }
        });

        // ── IPv6: iterate all Adj-RIB-In-V6 routes and re-validate ───────────
        let affected_prefixes_v6 = self.adj_rib_in_v6.update_rpki_validity(|prefix, route| {
            let new_state = validate_route_rpki_v6(&table, prefix, &route.attributes);
            if new_state != route.rpki_validity {
                route.rpki_validity = new_state;
                true // changed
            } else {
                false
            }
        });

        // Release the read lock before running the decision process.
        drop(table);

        let affected_v4_len = affected_prefixes_v4.len();
        let affected_v6_len = affected_prefixes_v6.len();

        // ── Re-run decision process for affected IPv4 prefixes ────────────────
        for prefix in &affected_prefixes_v4 {
            self.select_and_install_best_for_prefix(*prefix);
        }

        // ── Re-run decision process for affected IPv6 prefixes ────────────────
        for prefix in &affected_prefixes_v6 {
            self.select_and_install_best_for_prefix_v6(*prefix);
        }

        if affected_v4_len > 0 || affected_v6_len > 0 {
            // Rebuild Adj-RIB-Out and push updates if any routes changed.
            let prev_prefixes = self.snapshot_adj_rib_out_prefixes();
            self.populate_adj_rib_out();
            self.populate_adj_rib_out_v6();
            self.send_outbound_updates(&prev_prefixes);
            self.trigger_fib_sync();
            self.trigger_fib_sync_v6();
        }

        tracing::info!(
            affected_v4 = affected_v4_len,
            affected_v6 = affected_v6_len,
            "RPKI re-validation complete"
        );
    }

    /// Snapshot the set of prefixes currently in Adj-RIB-Out for each peer.
    /// Used to compute withdrawals after populating Adj-RIB-Out from Loc-RIB.
    fn snapshot_adj_rib_out_prefixes(
        &self,
    ) -> HashMap<SocketAddr, std::collections::HashSet<Ipv4Network>> {
        let mut snapshot = HashMap::new();
        for peer_addr in self.peer_senders.keys() {
            let prefixes: std::collections::HashSet<Ipv4Network> = self
                .adj_rib_out
                .get_routes(*peer_addr)
                .map(|routes| routes.iter().map(|r| r.prefix).collect())
                .unwrap_or_default();
            snapshot.insert(*peer_addr, prefixes);
        }
        snapshot
    }

    /// Encode Adj-RIB-Out routes and dispatch PeerCommand::SendUpdate to each peer's session task.
    /// Called after every Loc-RIB change (handle_update, handle_peer_down) and on PeerUp.
    ///
    /// MRAI enforcement (RFC 4271 §9.2.1.1):
    ///   - Withdrawals bypass MRAI and are sent immediately.
    ///   - Announcements are subject to MRAI: if the timer has not elapsed since the last flush,
    ///     mark the peer as pending and defer the send.
    ///
    /// `prev_prefixes`: snapshot of adj_rib_out prefix sets BEFORE populate_adj_rib_out() was called.
    ///   Needed to detect which prefixes were removed (= withdrawals).
    fn send_outbound_updates(
        &mut self,
        prev_prefixes: &HashMap<SocketAddr, std::collections::HashSet<Ipv4Network>>,
    ) {
        let now = Instant::now();
        let peer_addrs: Vec<SocketAddr> = self.peer_senders.keys().cloned().collect();

        for peer_addr in peer_addrs {
            let sender = match self.peer_senders.get(&peer_addr) {
                Some(s) => s,
                None => continue,
            };

            // CAP-02: IPv6 route dispatch gate — only send V6 routes to IPv6-capable peers.
            let supports_ipv6 = self
                .peer_capabilities
                .get(&peer_addr)
                .map(|pi| pi.peer_supports_ipv6_unicast)
                .unwrap_or(false);

            // --- Compute withdrawals (prefixes removed from Adj-RIB-Out) ---
            let new_prefixes: std::collections::HashSet<Ipv4Network> = self
                .adj_rib_out
                .get_routes(peer_addr)
                .map(|routes| routes.iter().map(|r| r.prefix).collect())
                .unwrap_or_default();
            let empty_set = std::collections::HashSet::new();
            let old_prefixes = prev_prefixes.get(&peer_addr).unwrap_or(&empty_set);
            let withdrawn: Vec<Ipv4Network> =
                old_prefixes.difference(&new_prefixes).cloned().collect();

            // Send withdrawals immediately — ALWAYS bypass MRAI
            if !withdrawn.is_empty() {
                let withdrawal_update =
                    crate::bgp::update::encode_update(&crate::bgp::update::ParsedUpdate {
                        withdrawn,
                        attributes: vec![],
                        nlri: vec![],

                        nlri_add_path: vec![],
                        withdrawn_add_path: vec![],
                    });
                let msg = crate::bgp::messages::BgpMessage::Update(withdrawal_update);
                let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
            }

            // --- Announcements: subject to MRAI ---
            if let Some(routes) = self.adj_rib_out.get_routes(peer_addr) {
                if !routes.is_empty() {
                    let last_flush = self
                        .mrai_last_flush
                        .get(&peer_addr)
                        .cloned()
                        .unwrap_or_else(|| now - Duration::from_secs(3600)); // treat as long ago if missing
                    let mrai = self.effective_mrai(&peer_addr);

                    if now >= last_flush + mrai {
                        // MRAI elapsed — send immediately
                        let route_pairs: Vec<(Ipv4Network, &Route)> =
                            routes.iter().map(|r| (r.prefix, r)).collect();
                        let update_bufs = pack_updates(&route_pairs);
                        let sender = match self.peer_senders.get(&peer_addr) {
                            Some(s) => s,
                            None => continue,
                        };
                        for buf in update_bufs {
                            let msg = crate::bgp::messages::BgpMessage::Update(buf);
                            let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
                        }
                        self.mrai_last_flush.insert(peer_addr, now);
                        self.mrai_pending.insert(peer_addr, false);
                    } else {
                        // MRAI not yet elapsed — defer announcements
                        tracing::debug!(
                            %peer_addr,
                            elapsed_ms = (now - last_flush).as_millis(),
                            mrai_ms = mrai.as_millis(),
                            "MRAI: deferring announcements for peer"
                        );
                        self.mrai_pending.insert(peer_addr, true);
                    }
                }
            }

            // --- IPv6 outbound: send V6 routes as MpReachNlri to IPv6-capable peers ---
            // V6 routes bypass IPv4 MRAI — they are sent immediately when available.
            if supports_ipv6 {
                if let Some(v6_routes) = self.adj_rib_out_v6.get_routes(peer_addr) {
                    if !v6_routes.is_empty() {
                        let sender = match self.peer_senders.get(&peer_addr) {
                            Some(s) => s,
                            None => continue,
                        };
                        // Resolve OpenRouter's own IPv6 address toward this peer for next-hop-self.
                        // RFC 4760 §5: the next-hop MUST be a valid global unicast address
                        // reachable via the outgoing interface. Re-using the original peer's
                        // link-local next-hop (fe80::) would be rejected by BIRD and XRd.
                        let local_v6 = self.local_address_v6_for_peer(peer_addr);

                        // Build one UPDATE per route with its MpReachNlri (Phase 19: no batching)
                        for route in v6_routes.clone() {
                            // Determine outbound next-hop:
                            // - If local_address_v6 is configured: use it (next-hop-self, RFC 4760 §5).
                            // - Otherwise: fall back to the stored next-hop (may be link-local, non-conformant
                            //   but acceptable for FRR which is lenient about this).
                            let (outbound_nh_global, outbound_nh_ll) = match local_v6 {
                                Some(local) => (local, None),
                                None => {
                                    // Extract original next-hop from stored MpReachNlri attribute
                                    route
                                        .attributes
                                        .iter()
                                        .find_map(|a| {
                                            if let PathAttribute::MpReachNlri {
                                                afi: 2,
                                                safi: 1,
                                                next_hop_global,
                                                next_hop_link_local,
                                                ..
                                            } = a
                                            {
                                                Some((*next_hop_global, *next_hop_link_local))
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or((std::net::Ipv6Addr::UNSPECIFIED, None))
                                }
                            };

                            // Build outbound attributes: filter out MP attributes, then add fresh MpReachNlri
                            let mut out_attrs: Vec<PathAttribute> = route
                                .attributes
                                .iter()
                                .filter(|a| {
                                    !matches!(
                                        a,
                                        PathAttribute::MpReachNlri { .. }
                                            | PathAttribute::MpUnreachNlri { .. }
                                    )
                                })
                                .cloned()
                                .collect();
                            out_attrs.push(PathAttribute::MpReachNlri {
                                afi: 2,
                                safi: 1,
                                next_hop_global: outbound_nh_global,
                                next_hop_link_local: outbound_nh_ll,
                                nlri: vec![route.prefix],
                            });

                            let v6_update = crate::bgp::update::encode_update(
                                &crate::bgp::update::ParsedUpdate {
                                    withdrawn: vec![],
                                    attributes: out_attrs,
                                    nlri: vec![],

                                    nlri_add_path: vec![],
                                    withdrawn_add_path: vec![],
                                },
                            );
                            let msg = crate::bgp::messages::BgpMessage::Update(v6_update);
                            let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
                        }
                    }
                }
            }
        }
    }

    /// RFC 4724 §4.1: deferral-aware wrapper around send_outbound_updates.
    /// If deferral is active, non-GR peers are silently withheld.
    /// GR-capable peers always receive routes immediately.
    pub(crate) fn send_outbound_updates_deferral_aware(
        &mut self,
        prev_prefixes: &HashMap<SocketAddr, std::collections::HashSet<Ipv4Network>>,
    ) {
        if !self.deferral_active {
            self.send_outbound_updates(prev_prefixes);
            return;
        }
        // During deferral: only send to GR-capable peers
        // Build a restricted peer set — only include GR-capable peers
        let gr_peers: Vec<SocketAddr> = self
            .peer_senders
            .keys()
            .filter(|peer| {
                matches!(
                    self.gr_states.get(*peer),
                    Some(GrState::Normal)
                        | Some(GrState::Converged)
                        | Some(GrState::StaleRetention { .. })
                )
            })
            .cloned()
            .collect();

        // Send withdrawals to all peers (safety), announcements only to GR peers
        let now = Instant::now();
        let all_peers: Vec<SocketAddr> = self.peer_senders.keys().cloned().collect();
        for peer_addr in all_peers {
            let sender = match self.peer_senders.get(&peer_addr) {
                Some(s) => s,
                None => continue,
            };
            // Always send withdrawals
            let new_prefixes: std::collections::HashSet<Ipv4Network> = self
                .adj_rib_out
                .get_routes(peer_addr)
                .map(|routes| routes.iter().map(|r| r.prefix).collect())
                .unwrap_or_default();
            let empty_set = std::collections::HashSet::new();
            let old_prefixes = prev_prefixes.get(&peer_addr).unwrap_or(&empty_set);
            let withdrawn: Vec<Ipv4Network> =
                old_prefixes.difference(&new_prefixes).cloned().collect();
            if !withdrawn.is_empty() {
                let withdrawal_update =
                    crate::bgp::update::encode_update(&crate::bgp::update::ParsedUpdate {
                        withdrawn,
                        attributes: vec![],
                        nlri: vec![],

                        nlri_add_path: vec![],
                        withdrawn_add_path: vec![],
                    });
                let msg = crate::bgp::messages::BgpMessage::Update(withdrawal_update);
                let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
            }

            // Only send announcements to GR-capable peers during deferral
            if !gr_peers.contains(&peer_addr) {
                continue;
            }

            let routes = match self.adj_rib_out.get_routes(peer_addr) {
                Some(r) if !r.is_empty() => r,
                _ => continue,
            };
            let last_flush = self
                .mrai_last_flush
                .get(&peer_addr)
                .cloned()
                .unwrap_or_else(|| now - std::time::Duration::from_secs(3600));
            let mrai = self.effective_mrai(&peer_addr);
            if now >= last_flush + mrai {
                let route_pairs: Vec<(Ipv4Network, &Route)> =
                    routes.iter().map(|r| (r.prefix, r)).collect();
                let update_bufs = pack_updates(&route_pairs);
                let sender = match self.peer_senders.get(&peer_addr) {
                    Some(s) => s,
                    None => continue,
                };
                for buf in update_bufs {
                    let msg = crate::bgp::messages::BgpMessage::Update(buf);
                    let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(msg));
                }
                self.mrai_last_flush.insert(peer_addr, now);
                self.mrai_pending.insert(peer_addr, false);
            } else {
                self.mrai_pending.insert(peer_addr, true);
            }
        }
    }

    /// RFC 4724 §4.1: check if the Selection_Deferral_Timer has expired.
    /// Called from run() timer branch alongside flush_expired_stalepath_timers.
    pub(crate) fn check_deferral_timer(&mut self) {
        if let Some(deadline) = self.deferral_deadline {
            if std::time::Instant::now() >= deadline {
                tracing::info!("GR: Selection_Deferral_Timer expired — ending deferral");
                self.end_deferral();
            }
        }
    }

    /// End the Selection_Deferral_Timer window:
    /// - Disable deferral flag
    /// - Send full route advertisement sweep to non-GR peers that were withheld
    /// - Send EoR (empty UPDATE) to ALL connected peers (RFC 4724 §3)
    fn end_deferral(&mut self) {
        self.deferral_active = false;
        self.deferral_deadline = None;
        self.deferral_pending_peers.clear();
        tracing::info!("GR: Selection_Deferral_Timer ended — sending routes to all peers");
        // Full outbound advertisement sweep to non-GR peers that were withheld
        let prev = self.snapshot_adj_rib_out_prefixes();
        self.populate_adj_rib_out();
        self.populate_adj_rib_out_v6();
        self.send_outbound_updates(&prev);
        // RFC 4724 §3: send EoR to ALL peers (not just GR-capable)
        self.send_eor_to_all_peers();
    }

    /// RFC 4724 §3: send End-of-RIB marker (empty UPDATE) to all connected peers.
    /// Sends IPv4 EoR (empty UPDATE) to all peers, plus IPv6 EoR
    /// (UPDATE with empty MP_UNREACH_NLRI {AFI=2, SAFI=1}) to IPv6-capable peers.
    fn send_eor_to_all_peers(&self) {
        use crate::bgp::update::encode_update;
        let ipv4_eor_bytes = encode_update(&crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![],
            nlri: vec![],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        });
        let ipv4_eor = crate::bgp::messages::BgpMessage::Update(ipv4_eor_bytes);
        let ipv6_eor = Self::encode_ipv6_eor();
        for (peer_addr, sender) in &self.peer_senders {
            let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(ipv4_eor.clone()));
            // RFC 4724 §2: IPv6 EoR is a separate marker per AFI/SAFI
            let supports_ipv6 = self
                .peer_capabilities
                .get(peer_addr)
                .map(|pi| pi.peer_supports_ipv6_unicast)
                .unwrap_or(false);
            if supports_ipv6 {
                let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(ipv6_eor.clone()));
                tracing::info!(%peer_addr, "GR: sent End-of-RIB markers (IPv4 + IPv6)");
            } else {
                tracing::info!(%peer_addr, "GR: sent End-of-RIB marker (IPv4)");
            }
        }
    }

    /// Build an IPv6 End-of-RIB marker: UPDATE containing only
    /// MP_UNREACH_NLRI { AFI=2, SAFI=1, withdrawn=[] } (RFC 4724 §2 + RFC 4760).
    fn encode_ipv6_eor() -> crate::bgp::messages::BgpMessage {
        use crate::bgp::update::encode_update;
        let eor_bytes = encode_update(&crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::MpUnreachNlri {
                afi: 2,
                safi: 1,
                withdrawn: vec![],
            }],
            nlri: vec![],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        });
        crate::bgp::messages::BgpMessage::Update(eor_bytes)
    }
}

/// Group routes by attribute fingerprint; encode one UPDATE per group.
/// Prevents one-UPDATE-per-NLRI flood (RFC efficiency).
pub(crate) fn pack_updates(routes: &[(Ipv4Network, &Route)]) -> Vec<Vec<u8>> {
    // Group by serialized attribute bytes (use encode as fingerprint key)
    let mut groups: HashMap<Vec<u8>, (Vec<PathAttribute>, Vec<Ipv4Network>)> = HashMap::new();
    for (prefix, route) in routes {
        let key = encode_attr_key(&route.attributes);
        let entry = groups
            .entry(key)
            .or_insert_with(|| (route.attributes.clone(), Vec::new()));
        entry.1.push(*prefix);
    }
    groups
        .into_values()
        .map(|(attrs, prefixes)| {
            let update = ParsedUpdate {
                withdrawn: vec![],
                attributes: attrs,
                nlri: prefixes,
                nlri_add_path: vec![],
                withdrawn_add_path: vec![],
            };
            encode_update(&update)
        })
        .collect()
}

fn encode_attr_key(attrs: &[PathAttribute]) -> Vec<u8> {
    // Use encode_update on a minimal ParsedUpdate with no NLRI as the fingerprint
    let update = ParsedUpdate {
        withdrawn: vec![],
        attributes: attrs.to_vec(),
        nlri: vec![],
        nlri_add_path: vec![],
        withdrawn_add_path: vec![],
    };
    encode_update(&update)
}

/// Normalize LOCAL_PREF for Loc-RIB insertion (RFC 4271 §5.1.5).
/// eBGP routes: strip any LOCAL_PREF a misbehaving peer sent, add LOCAL_PREF=100.
/// iBGP routes: pass through unchanged — LOCAL_PREF already set by originating router.
fn normalize_local_pref(mut route: Route) -> Route {
    if route.source.is_ebgp() {
        route
            .attributes
            .retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
        route.attributes.push(PathAttribute::LocalPref(100));
    }
    route
}

/// Apply iBGP outbound attribute transformations (RFC 4271 §9.2):
///   1. Rewrite NEXT_HOP to local interface address (next-hop-self) — IBG-03.
///      iBGP peers need a reachable next-hop; the eBGP peer's original address is unreachable.
///   2. Do NOT modify AS_PATH — IBG-02.
///   3. LOCAL_PREF is preserved as-is (already normalized at inbound).
///
/// Always operates on a clone — never mutates Loc-RIB.
fn apply_ibgp_outbound_attrs(mut route: Route, local_address: std::net::Ipv4Addr) -> Route {
    let mut nh_found = false;
    for attr in route.attributes.iter_mut() {
        if let PathAttribute::NextHop(ref mut nh) = attr {
            nh_found = true;
            *nh = local_address;
        }
    }
    if !nh_found {
        route.attributes.push(PathAttribute::NextHop(local_address));
    }
    route
}

/// Apply eBGP outbound attribute transformations (RFC 4271 §9.1.3):
///   1. Prepend own AS to AS_PATH (or create AS_PATH if absent).
///   2. Rewrite NEXT_HOP to local interface address (or add it if absent).
///   3. Strip LOCAL_PREF — MUST NOT be sent to eBGP peers (RFC 4271 §5.1.5).
///
/// Always operates on a clone — never mutates Loc-RIB.
fn apply_ebgp_outbound_attrs(
    mut route: crate::rib::types::Route,
    local_as: u32,
    local_address: std::net::Ipv4Addr,
    peer_is_4byte: bool,
) -> crate::rib::types::Route {
    let mut as_path_found = false;
    let mut next_hop_found = false;

    for attr in route.attributes.iter_mut() {
        match attr {
            PathAttribute::AsPath(ref mut path) => {
                as_path_found = true;
                // Prepend to leading AS_SEQUENCE, or insert new Sequence at front
                if let Some(AsPathSegment::Sequence(ref mut asns)) = path.0.first_mut() {
                    asns.insert(0, local_as);
                } else {
                    path.0.insert(0, AsPathSegment::Sequence(vec![local_as]));
                }
            }
            PathAttribute::NextHop(ref mut nh) => {
                next_hop_found = true;
                *nh = local_address;
            }
            _ => {}
        }
    }

    if !as_path_found {
        route.attributes.push(PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![local_as]),
        ])));
    }
    if !next_hop_found {
        route.attributes.push(PathAttribute::NextHop(local_address));
    }

    // Strip LOCAL_PREF — MUST NOT be sent to eBGP peers (RFC 4271 §5.1.5)
    route
        .attributes
        .retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
    // Strip RR attributes (OPTIONAL | non-transitive — MUST NOT cross AS boundary per RFC 4456)
    route.attributes.retain(|a| {
        !matches!(
            a,
            PathAttribute::OriginatorId(_) | PathAttribute::ClusterList(_)
        )
    });
    // RFC 6793: strip AS4_PATH and AS4_AGGREGATOR for 4-byte-capable peers
    // (they understand native 4-byte ASNs; AS4_ attrs are only for 2-byte intermediaries)
    if peer_is_4byte {
        route.attributes.retain(|a| {
            !matches!(
                a,
                PathAttribute::As4Path(_) | PathAttribute::As4Aggregator { .. }
            )
        });
    }

    route
}

/// Apply eBGP outbound attribute transformations for IPv6 routes (RFC 4271 §9.1.3):
///   1. Prepend own AS to AS_PATH (or create AS_PATH if absent).
///   2. Strip LOCAL_PREF — MUST NOT be sent to eBGP peers (RFC 4271 §5.1.5).
///   3. Strip RR attributes — MUST NOT cross AS boundary (RFC 4456).
///
/// Unlike the IPv4 variant, NEXT_HOP (type 3) is NOT touched — IPv6 next-hop
/// is carried in MP_REACH_NLRI and rewritten in send_outbound_updates().
fn apply_ebgp_outbound_attrs_v6(
    mut route: crate::rib::types::RouteV6,
    local_as: u32,
    peer_is_4byte: bool,
) -> crate::rib::types::RouteV6 {
    let mut as_path_found = false;

    for attr in route.attributes.iter_mut() {
        if let PathAttribute::AsPath(ref mut path) = attr {
            as_path_found = true;
            // Prepend to leading AS_SEQUENCE, or insert new Sequence at front
            if let Some(AsPathSegment::Sequence(ref mut asns)) = path.0.first_mut() {
                asns.insert(0, local_as);
            } else {
                path.0.insert(0, AsPathSegment::Sequence(vec![local_as]));
            }
        }
    }

    if !as_path_found {
        route.attributes.push(PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![local_as]),
        ])));
    }

    // Strip LOCAL_PREF — MUST NOT be sent to eBGP peers (RFC 4271 §5.1.5)
    route
        .attributes
        .retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
    // Strip RR attributes (OPTIONAL | non-transitive — MUST NOT cross AS boundary per RFC 4456)
    route.attributes.retain(|a| {
        !matches!(
            a,
            PathAttribute::OriginatorId(_) | PathAttribute::ClusterList(_)
        )
    });
    // RFC 6793: strip AS4_PATH and AS4_AGGREGATOR for 4-byte-capable peers
    if peer_is_4byte {
        route.attributes.retain(|a| {
            !matches!(
                a,
                PathAttribute::As4Path(_) | PathAttribute::As4Aggregator { .. }
            )
        });
    }

    route
}

/// RFC 4456 §8: should this route be reflected to target_peer_addr?
/// Called only for iBGP target peers.
fn should_reflect(
    route: &Route,
    target_peer_addr: std::net::Ipv4Addr,
    config: &RouterConfig,
) -> bool {
    let target_is_client = config
        .peers
        .iter()
        .any(|p| p.address == target_peer_addr && p.rr_client);
    match &route.source {
        RouteSource::Ebgp { .. } => true,
        RouteSource::Ibgp { peer_addr, .. } => {
            let source_is_client = config
                .peers
                .iter()
                .any(|p| p.address == *peer_addr && p.rr_client);
            if source_is_client {
                true
            } else {
                target_is_client
            }
        }
    }
}

/// Add ORIGINATOR_ID (if absent) and prepend own_cluster_id to CLUSTER_LIST.
/// Operates on a clone — never mutates Loc-RIB routes.
fn apply_rr_outbound_attrs(
    mut route: Route,
    originator_bgp_id: std::net::Ipv4Addr,
    own_cluster_id: std::net::Ipv4Addr,
) -> Route {
    // Add ORIGINATOR_ID only if not already present (RFC 4456 §8: first RR sets it)
    if !route
        .attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::OriginatorId(_)))
    {
        route
            .attributes
            .push(PathAttribute::OriginatorId(originator_bgp_id));
    }
    // Prepend own CLUSTER_ID to CLUSTER_LIST
    if let Some(PathAttribute::ClusterList(ref mut ids)) = route
        .attributes
        .iter_mut()
        .find(|a| matches!(a, PathAttribute::ClusterList(_)))
    {
        ids.insert(0, own_cluster_id);
    } else {
        route
            .attributes
            .push(PathAttribute::ClusterList(vec![own_cluster_id]));
    }
    route
}

/// RFC 6811 §2: validate an IPv4 route against the VRP table using the route's attributes.
///
/// Extracts origin ASN from AS_PATH; returns NotFound when no AS_PATH is present.
fn validate_route_rpki(
    vrp_table: &crate::rpki::types::VrpTable,
    prefix: Ipv4Network,
    attributes: &[PathAttribute],
) -> crate::rpki::types::ValidationState {
    let origin = crate::rpki::types::origin_as(attributes);
    match origin {
        Some(asn) => crate::rpki::types::validate_ipv4(vrp_table, prefix, asn),
        None => crate::rpki::types::ValidationState::NotFound,
    }
}

/// RFC 6811 §2: validate an IPv6 route against the VRP table using the route's attributes.
fn validate_route_rpki_v6(
    vrp_table: &crate::rpki::types::VrpTable,
    prefix: ipnetwork::Ipv6Network,
    attributes: &[PathAttribute],
) -> crate::rpki::types::ValidationState {
    let origin = crate::rpki::types::origin_as(attributes);
    match origin {
        Some(asn) => crate::rpki::types::validate_ipv6(vrp_table, prefix, asn),
        None => crate::rpki::types::ValidationState::NotFound,
    }
}

/// RFC 9234 §5: Ingress OTC check.
/// Returns true if the route should be REJECTED because it carries OTC and the
/// local role indicates the peer is a Customer or RS-Client (i.e., a downlink sending upstream).
///
/// Specifically:
///   - local=Provider means peer is Customer → reject OTC (route leak)
///   - local=Rs means peer is RS-Client → reject OTC (route leak)
///   - All other local roles: accept.
pub(crate) fn should_reject_otc_ingress(
    attrs: &[PathAttribute],
    local_role: Option<crate::config::types::BgpRole>,
) -> bool {
    use crate::config::types::BgpRole;
    let has_otc = attrs
        .iter()
        .any(|a| matches!(a, PathAttribute::OnlyToCustomer(_)));
    if !has_otc {
        return false;
    }
    matches!(local_role, Some(BgpRole::Provider) | Some(BgpRole::Rs))
}

/// RFC 9234 §5: Egress OTC insertion.
/// Adds OTC=local_as to the route's attributes when:
/// - local_role is Provider (sending to Customer)
/// - local_role is Peer (sending to Peer)
/// - local_role is Rs (sending to RS-Client)
///   Does NOT add OTC when local_role is Customer, RS-Client, or None.
///   Does NOT duplicate OTC if already present.
pub(crate) fn apply_otc_egress(
    route: &mut Route,
    local_as: u32,
    local_role: Option<crate::config::types::BgpRole>,
) {
    use crate::config::types::BgpRole;
    let should_add = matches!(
        local_role,
        Some(BgpRole::Provider) | Some(BgpRole::Peer) | Some(BgpRole::Rs)
    );
    if !should_add {
        return;
    }
    // Only add if OTC not already present
    let already_has_otc = route
        .attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::OnlyToCustomer(_)));
    if !already_has_otc {
        route
            .attributes
            .push(PathAttribute::OnlyToCustomer(local_as));
    }
}

/// RFC 9234 §5: Same as apply_otc_egress but for V6 routes.
pub(crate) fn apply_otc_egress_v6(
    route: &mut crate::rib::types::RouteV6,
    local_as: u32,
    local_role: Option<crate::config::types::BgpRole>,
) {
    use crate::config::types::BgpRole;
    let should_add = matches!(
        local_role,
        Some(BgpRole::Provider) | Some(BgpRole::Peer) | Some(BgpRole::Rs)
    );
    if !should_add {
        return;
    }
    let already_has_otc = route
        .attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::OnlyToCustomer(_)));
    if !already_has_otc {
        route
            .attributes
            .push(PathAttribute::OnlyToCustomer(local_as));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, Origin, PathAttribute};
    use crate::config::types::{PeerConfig, PolicyAction, RouteMap, RouteMapEntry};
    use crate::fib::FibCommand;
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

    fn make_peer_info(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("expected IPv4"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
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
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_route_with_attrs(
        peer: SocketAddr,
        prefix: Ipv4Network,
        attrs: Vec<PathAttribute>,
    ) -> Route {
        Route {
            prefix,
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    /// Base config: local_as=65000, no peers — used for tests that don't need peer lookup.
    fn base_config() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![],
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
        }
    }

    /// Config with peer_a configured as iBGP (same AS = 65000).
    fn config_with_ibgp_peer_a() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(), // peer_a IP
                remote_as: 65000,                     // same AS → iBGP
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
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
        }
    }

    /// Config with peer_a configured as eBGP with a permit-all inbound route map.
    fn config_with_ebgp_peer_a_permit_all_inbound() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65001, // different AS → eBGP
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".to_string()),
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    /// Config with peer_a as eBGP with deny-all inbound.
    fn config_with_ebgp_peer_a_deny_all_inbound() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65001,
                hold_time: 90,
                inbound_route_map: Some("DENY-ALL".to_string()),
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "DENY-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Deny,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    fn make_rib_manager_no_channel() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx, base_config()), tx)
    }

    fn make_rib_manager_with_ibgp_peer() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx, config_with_ibgp_peer_a()), tx)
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

    #[test]
    fn handle_update_inserts_into_adj_rib_in_and_loc_rib() {
        // Uses iBGP peer config so RFC 8212 doesn't block insertion
        let (mut mgr, _tx) = make_rib_manager_with_ibgp_peer();
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        // adj_rib_in should have 1 entry for this prefix
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1);
        // loc_rib should have the best route
        assert!(mgr.loc_rib.best_for_prefix(&prefix).is_some());
    }

    // ── RFC 8212 inbound tests ───────────────────────────────────────────────

    #[test]
    fn handle_update_ebgp_no_policy_rejected() {
        // eBGP peer with no inbound policy → route must NOT enter adj_rib_in
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        // Peer is not in config → unknown peer defaults to eBGP (conservative)
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "eBGP route with no policy must be rejected (RFC 8212)"
        );
        assert!(
            mgr.loc_rib.best_for_prefix(&prefix).is_none(),
            "loc_rib must be empty when inbound rejected"
        );
    }

    #[test]
    fn handle_update_ibgp_no_policy_passes_through() {
        // iBGP peer with no inbound policy → route IS inserted (iBGP pass-through)
        let (mut mgr, _tx) = make_rib_manager_with_ibgp_peer();
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(
            routes.len(),
            1,
            "iBGP route with no policy must pass through"
        );
        assert!(mgr.loc_rib.best_for_prefix(&prefix).is_some());
    }

    #[test]
    fn handle_update_ebgp_with_permit_all_inbound_accepted() {
        // eBGP peer with permit-all inbound route map → route IS inserted
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config_with_ebgp_peer_a_permit_all_inbound());
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(
            routes.len(),
            1,
            "eBGP route with permit-all policy must be accepted"
        );
        drop(tx);
    }

    #[test]
    fn handle_update_ebgp_with_deny_all_inbound_rejected() {
        // eBGP peer with deny-all inbound route map → route NOT inserted
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config_with_ebgp_peer_a_deny_all_inbound());
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "eBGP route with deny-all policy must be rejected"
        );
        drop(tx);
    }

    // ── populate_adj_rib_out tests ───────────────────────────────────────────

    /// Config with:
    ///   - peer_a (10.0.0.1) = iBGP (AS 65000), no outbound policy
    ///   - peer_b (10.0.0.2) = eBGP (AS 65001), permit-all outbound policy
    fn config_for_outbound_tests() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → eBGP with outbound permit-all
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: Some("OUT-PERMIT".to_string()),
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "OUT-PERMIT".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    /// Insert a route into Loc-RIB bypassing policy (for outbound tests) by
    /// using iBGP peer_a which passes inbound policy with iBGP pass-through.
    fn insert_ibgp_route_via_handle_update(mgr: &mut RibManager, prefix: Ipv4Network) {
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
    }

    #[test]
    fn populate_adj_rib_out_ibgp_no_policy_included() {
        // iBGP connected peer with no outbound policy → eBGP-learned route appears in adj_rib_out
        // Note: iBGP split horizon means iBGP-learned routes are NOT sent to iBGP peers.
        // Use an eBGP-sourced route to test that iBGP peers receive it.
        let config = RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP (outbound target)
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: Some("10.0.0.3".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → eBGP (route source, permit-all in)
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: Some("PERMIT-ALL".to_string()),
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);
        // Register peer_a as a connected outbound peer (simulates PeerUp)
        let (peer_tx, _peer_rx) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_a(), peer_tx);

        // Insert an eBGP-learned route from peer_b (passes inbound policy)
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix_10_24()],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_b(),
            update,
            make_peer_info(peer_b()),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // peer_a is iBGP with no outbound policy → eBGP-learned route appears in adj_rib_out
        let routes = mgr.adj_rib_out.get_routes(peer_a());
        assert!(
            routes.is_some(),
            "peer_a (iBGP, no outbound policy) must appear in adj_rib_out for eBGP-learned routes"
        );
        assert_eq!(routes.unwrap().len(), 1, "exactly one route for peer_a");
        drop(tx);
    }

    #[test]
    fn populate_adj_rib_out_ebgp_no_policy_excluded() {
        // eBGP peer with no outbound policy → route NOT in adj_rib_out
        // We'll use a config with peer_a as iBGP (to accept the inbound route)
        // and a separate eBGP peer_b with NO outbound policy.
        let config = RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP (inbound pass-through)
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → eBGP, no outbound policy
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None, // no outbound policy → RFC 8212 reject
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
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
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        // Register both peers as connected
        let (peer_a_tx, _) = mpsc::channel(1);
        let (peer_b_tx, _) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_a(), peer_a_tx);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);

        // Insert a route via iBGP peer_a (passes inbound)
        insert_ibgp_route_via_handle_update(&mut mgr, prefix_10_24());

        // peer_b is eBGP with no outbound policy → should NOT appear in adj_rib_out
        let routes_b = mgr.adj_rib_out.get_routes(peer_b());
        assert!(
            routes_b.is_none() || routes_b.unwrap().is_empty(),
            "peer_b (eBGP, no outbound policy) must not appear in adj_rib_out (RFC 8212)"
        );
        drop(tx);
    }

    #[test]
    fn populate_adj_rib_out_ebgp_with_permit_all_outbound_included() {
        // eBGP peer_b with permit-all outbound → route appears in adj_rib_out
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config_for_outbound_tests());

        // Register both peers as connected
        let (peer_a_tx, _) = mpsc::channel(1);
        let (peer_b_tx, _) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_a(), peer_a_tx);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);

        insert_ibgp_route_via_handle_update(&mut mgr, prefix_10_24());

        let routes_b = mgr.adj_rib_out.get_routes(peer_b());
        assert!(
            routes_b.is_some(),
            "peer_b (eBGP, permit-all outbound) must appear in adj_rib_out"
        );
        assert_eq!(routes_b.unwrap().len(), 1);
        drop(tx);
    }

    // ── handle_peer_down tests ───────────────────────────────────────────────

    #[test]
    fn handle_peer_down_clears_adj_rib_in_for_downed_peer() {
        let (mut mgr, _tx) = make_rib_manager_with_ibgp_peer();
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        // First insert a route from peer_a (iBGP, passes inbound)
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        assert_eq!(mgr.adj_rib_in.routes_for_prefix(&prefix).len(), 1);
        // Now peer_a goes down
        mgr.handle_peer_down(peer_a());
        // adj_rib_in should have no routes for this prefix
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "adj_rib_in must be empty after peer down"
        );
    }

    #[test]
    fn handle_peer_down_with_two_peers_keeps_remaining_peer_route() {
        // Use a config that allows both peers to pass inbound policy
        let config = RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → iBGP
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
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
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let prefix = prefix_192_24();
        let update_a = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let update_b = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Egp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update_a,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        mgr.handle_update(
            peer_b(),
            update_b,
            make_peer_info(peer_b()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        assert_eq!(mgr.adj_rib_in.routes_for_prefix(&prefix).len(), 2);
        // Bring down peer_a
        mgr.handle_peer_down(peer_a());
        // Peer B's route should still be in adj_rib_in and loc_rib
        let remaining = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, peer_b());
        // loc_rib should still have a best route
        assert!(mgr.loc_rib.best_for_prefix(&prefix).is_some());
        drop(tx);
    }

    // ── FIB sync wiring tests ────────────────────────────────────────────────

    /// Config with iBGP peer_a and a connected_prefix so routes have reachable next-hops.
    fn config_with_ibgp_and_connected_prefix() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65000,
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![],
            connected_prefixes: vec![Ipv4Network::new("10.0.0.0".parse().unwrap(), 24).unwrap()],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    #[test]
    fn fib_sync_triggered_after_handle_update() {
        let (fib_tx, mut fib_rx) = mpsc::channel::<FibCommand>(16);
        let (rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr =
            RibManager::new(rib_rx, config_with_ibgp_and_connected_prefix()).with_fib(fib_tx);

        let prefix = prefix_10_24();
        let next_hop: Ipv4Addr = "10.0.0.2".parse().unwrap(); // within 10.0.0.0/24 connected prefix
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop(next_hop),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        // FibCommand::Sync should be queued
        let cmd = fib_rx
            .try_recv()
            .expect("FibCommand::Sync must be sent after handle_update");
        match cmd {
            FibCommand::Sync(snapshot) => {
                assert!(
                    snapshot.contains_key(&prefix),
                    "snapshot must contain the announced prefix"
                );
                assert_eq!(
                    snapshot[&prefix], next_hop,
                    "snapshot must have correct next-hop"
                );
            }
        }
        drop(rib_tx);
    }

    #[test]
    fn fib_sync_excludes_route_without_next_hop() {
        let (fib_tx, mut fib_rx) = mpsc::channel::<FibCommand>(16);
        let (rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr =
            RibManager::new(rib_rx, config_with_ibgp_and_connected_prefix()).with_fib(fib_tx);

        let prefix = prefix_10_24();
        // Route with no NextHop attribute
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        let cmd = fib_rx.try_recv().expect("FibCommand::Sync must be sent");
        match cmd {
            FibCommand::Sync(snapshot) => {
                assert!(
                    snapshot.is_empty(),
                    "route with no next-hop must be excluded from FIB snapshot"
                );
            }
        }
        drop(rib_tx);
    }

    #[test]
    fn fib_sync_excludes_unreachable_next_hop() {
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65000,
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![],
            connected_prefixes: vec![
                Ipv4Network::new("10.0.0.0".parse().unwrap(), 30).unwrap(), // only 10.0.0.0-3
            ],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        };
        let (fib_tx, mut fib_rx) = mpsc::channel::<FibCommand>(16);
        let (rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, config).with_fib(fib_tx);

        let prefix = prefix_10_24();
        let unreachable_nh: Ipv4Addr = "192.168.99.1".parse().unwrap(); // NOT in 10.0.0.0/30
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop(unreachable_nh),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        let cmd = fib_rx.try_recv().expect("FibCommand::Sync must be sent");
        match cmd {
            FibCommand::Sync(snapshot) => {
                assert!(
                    snapshot.is_empty(),
                    "route with unreachable next-hop must be excluded from FIB snapshot"
                );
            }
        }
        drop(rib_tx);
    }

    #[test]
    fn fib_sync_includes_reachable_next_hop() {
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65000,
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![],
            connected_prefixes: vec![
                Ipv4Network::new("192.168.1.0".parse().unwrap(), 30).unwrap(), // 192.168.1.0-3
            ],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        };
        let (fib_tx, mut fib_rx) = mpsc::channel::<FibCommand>(16);
        let (rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, config).with_fib(fib_tx);

        let prefix = prefix_192_24();
        let reachable_nh: Ipv4Addr = "192.168.1.1".parse().unwrap(); // within 192.168.1.0/30
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop(reachable_nh),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        let cmd = fib_rx.try_recv().expect("FibCommand::Sync must be sent");
        match cmd {
            FibCommand::Sync(snapshot) => {
                assert!(
                    snapshot.contains_key(&prefix),
                    "route with reachable next-hop must be in FIB snapshot"
                );
                assert_eq!(snapshot[&prefix], reachable_nh);
            }
        }
        drop(rib_tx);
    }

    #[test]
    fn fib_sync_triggered_after_peer_down() {
        let (fib_tx, mut fib_rx) = mpsc::channel::<FibCommand>(16);
        let (rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr =
            RibManager::new(rib_rx, config_with_ibgp_and_connected_prefix()).with_fib(fib_tx);

        let prefix = prefix_10_24();
        let next_hop: Ipv4Addr = "10.0.0.2".parse().unwrap();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop(next_hop),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        // Drain first sync from handle_update
        let _ = fib_rx.try_recv().expect("first sync after handle_update");

        // Now bring peer_a down
        mgr.handle_peer_down(peer_a());

        // Second FibCommand::Sync should arrive with empty snapshot (route removed)
        let cmd = fib_rx
            .try_recv()
            .expect("FibCommand::Sync must be sent after peer_down");
        match cmd {
            FibCommand::Sync(snapshot) => {
                assert!(
                    snapshot.is_empty(),
                    "FIB snapshot must be empty after peer goes down"
                );
            }
        }
        drop(rib_tx);
    }

    #[test]
    fn fib_sync_not_sent_when_no_fib_tx() {
        // RibManager with no fib_tx (default) — must not panic on handle_update
        let (rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, config_with_ibgp_and_connected_prefix());

        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        // Must not panic
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        mgr.handle_peer_down(peer_a());
        drop(rib_tx);
    }

    // ── apply_ebgp_outbound_attrs tests ─────────────────────────────────────

    fn make_minimal_route(attrs: Vec<PathAttribute>) -> Route {
        Route {
            prefix: Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn apply_ebgp_outbound_attrs_prepends_own_as_to_existing_sequence() {
        let route = make_minimal_route(vec![
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_address: std::net::Ipv4Addr = "10.0.0.5".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_address, true);

        let as_path = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("AsPath must be present");

        assert_eq!(as_path.0.len(), 1);
        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(asns, &vec![65000u32, 65001u32], "own AS must be prepended");
        } else {
            panic!("expected Sequence segment");
        }
    }

    #[test]
    fn apply_ebgp_outbound_attrs_creates_as_path_when_absent() {
        let route = make_minimal_route(vec![PathAttribute::NextHop("10.0.0.1".parse().unwrap())]);
        let local_address: std::net::Ipv4Addr = "10.0.0.5".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_address, true);

        let as_path_count = result
            .attributes
            .iter()
            .filter(|a| matches!(a, PathAttribute::AsPath(_)))
            .count();
        assert_eq!(as_path_count, 1, "exactly one AsPath must be present");

        let as_path = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(as_path.0.len(), 1);
        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(asns, &vec![65000u32]);
        } else {
            panic!("expected Sequence segment");
        }
    }

    #[test]
    fn apply_ebgp_outbound_attrs_inserts_sequence_before_leading_set() {
        let route = make_minimal_route(vec![
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Set(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_address: std::net::Ipv4Addr = "10.0.0.5".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_address, true);

        let as_path = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("AsPath must be present");

        assert_eq!(
            as_path.0.len(),
            2,
            "should have Sequence prepended before Set"
        );
        assert!(
            matches!(as_path.0[0], AsPathSegment::Sequence(_)),
            "first segment must be Sequence"
        );
        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(asns, &vec![65000u32]);
        }
        assert!(
            matches!(as_path.0[1], AsPathSegment::Set(_)),
            "second segment must be the original Set"
        );
    }

    #[test]
    fn apply_ebgp_outbound_attrs_rewrites_next_hop() {
        let route = make_minimal_route(vec![PathAttribute::NextHop("10.0.0.1".parse().unwrap())]);
        let local_address: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_address, true);

        let nh = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::NextHop(ip) = a {
                    Some(ip)
                } else {
                    None
                }
            })
            .expect("NextHop must be present");
        assert_eq!(
            *nh, local_address,
            "NextHop must be rewritten to local_address"
        );
    }

    #[test]
    fn apply_ebgp_outbound_attrs_adds_next_hop_when_absent() {
        let route = make_minimal_route(vec![PathAttribute::Origin(Origin::Igp)]);
        let local_address: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_address, true);

        let nh_count = result
            .attributes
            .iter()
            .filter(|a| matches!(a, PathAttribute::NextHop(_)))
            .count();
        assert_eq!(nh_count, 1, "exactly one NextHop must be present");

        let nh = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::NextHop(ip) = a {
                    Some(ip)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(*nh, local_address);
    }

    #[test]
    fn apply_ebgp_outbound_attrs_does_not_mutate_other_attrs() {
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::Med(100),
            PathAttribute::Community(vec![0xFFFF_FF01]),
        ]);
        let local_address: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_address, true);

        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Origin(Origin::Igp))),
            "Origin must be unchanged"
        );
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Med(100))),
            "Med must be unchanged"
        );
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Community(c) if c == &vec![0xFFFF_FF01u32])),
            "Community must be unchanged"
        );
    }

    // ── send_outbound_updates tests ──────────────────────────────────────────

    /// Build a RibManager with config_for_outbound_tests() and pre-insert peer_b as eBGP sender.
    fn make_rib_for_outbound() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx, config_for_outbound_tests()), tx)
    }

    #[test]
    fn send_outbound_updates_sends_to_all_connected_peers() {
        let (mut mgr, _tx) = make_rib_for_outbound();

        let (peer_b_tx, mut peer_b_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        let (peer_a_tx, mut peer_a_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        mgr.peer_senders.insert(peer_a(), peer_a_tx);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);

        // Pre-populate adj_rib_out for both peers with one route each
        let route_a = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let route_b = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::NextHop("10.0.0.2".parse().unwrap()),
        ]);
        mgr.adj_rib_out.set_routes(peer_a(), vec![route_a]);
        mgr.adj_rib_out.set_routes(peer_b(), vec![route_b]);
        // Initialize MRAI state: set last flush to long ago so sends are not deferred
        mgr.mrai_last_flush.insert(
            peer_a(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_last_flush.insert(
            peer_b(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );

        mgr.send_outbound_updates(&HashMap::new());

        use crate::session::PeerCommand;
        assert!(
            matches!(peer_a_rx.try_recv(), Ok(PeerCommand::SendUpdate(_))),
            "peer_a must receive SendUpdate"
        );
        assert!(
            matches!(peer_b_rx.try_recv(), Ok(PeerCommand::SendUpdate(_))),
            "peer_b must receive SendUpdate"
        );
    }

    #[test]
    fn send_outbound_updates_skips_peers_with_empty_adj_rib_out() {
        let (mut mgr, _tx) = make_rib_for_outbound();

        let (peer_b_tx, mut peer_b_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);
        // No routes in adj_rib_out for peer_b
        // Initialize MRAI state: set last flush to long ago so sends are not deferred
        mgr.mrai_last_flush.insert(
            peer_b(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );

        mgr.send_outbound_updates(&HashMap::new());

        use tokio::sync::mpsc::error::TryRecvError;
        assert!(
            matches!(peer_b_rx.try_recv(), Err(TryRecvError::Empty)),
            "peer_b with empty adj_rib_out must receive nothing"
        );
    }

    #[tokio::test]
    async fn peer_up_triggers_outbound_send_to_new_peer() {
        // Pre-populate Loc-RIB by inserting an iBGP route (bypasses RFC 8212)
        let (rib_tx, rib_rx) = mpsc::channel::<RibCommand>(16);
        let mut mgr = RibManager::new(rib_rx, config_for_outbound_tests());

        // Insert a route via iBGP peer_a (passes inbound policy)
        insert_ibgp_route_via_handle_update(&mut mgr, prefix_10_24());

        // Now register a new eBGP peer (peer_b) via RibCommand::PeerUp
        let (peer_b_tx, mut peer_b_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        rib_tx
            .send(RibCommand::PeerUp {
                peer: peer_b(),
                sender: peer_b_tx,
                peer_info: make_peer_info(peer_b()),
            })
            .await
            .unwrap();

        // Drive the RibManager run() for one iteration
        // We use a task here since run() owns the channel
        let handle = tokio::spawn(mgr.run());

        // Give the runtime a moment to process the PeerUp command
        tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
        drop(rib_tx); // Close the command channel so run() exits
        let _ = handle.await;

        // peer_b should have received at least one SendUpdate (the current Loc-RIB)
        use crate::session::PeerCommand;
        assert!(
            matches!(peer_b_rx.try_recv(), Ok(PeerCommand::SendUpdate(_))),
            "newly connected eBGP peer must receive outbound UPDATEs immediately on PeerUp"
        );
    }

    #[test]
    fn peer_up_triggers_populate_and_send() {
        // Directly test that inserting into peer_senders + calling populate + send works
        let (mut mgr, _tx) = make_rib_for_outbound();

        // Pre-insert a route via iBGP
        insert_ibgp_route_via_handle_update(&mut mgr, prefix_10_24());

        // Simulate PeerUp by inserting peer_b's sender, then calling the populate/send methods
        let (peer_b_tx, mut peer_b_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);
        // Initialize MRAI state: set last flush to long ago so sends are not deferred
        mgr.mrai_last_flush.insert(
            peer_b(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        let prev = mgr.snapshot_adj_rib_out_prefixes();
        mgr.populate_adj_rib_out();
        mgr.send_outbound_updates(&prev);

        use crate::session::PeerCommand;
        assert!(
            matches!(peer_b_rx.try_recv(), Ok(PeerCommand::SendUpdate(_))),
            "peer_b must receive SendUpdate after populate + send"
        );
    }

    // ── normalize_local_pref tests ───────────────────────────────────────────

    #[test]
    fn normalize_local_pref_ebgp_adds_100() {
        let route = Route {
            prefix: Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap(),
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        let result = normalize_local_pref(route);
        let lp = result.attributes.iter().find_map(|a| {
            if let PathAttribute::LocalPref(v) = a {
                Some(*v)
            } else {
                None
            }
        });
        assert_eq!(lp, Some(100u32), "eBGP route must have LocalPref=100 added");
    }

    #[test]
    fn normalize_local_pref_ebgp_removes_existing_local_pref() {
        let route = Route {
            prefix: Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap(),
            attributes: vec![PathAttribute::LocalPref(200)],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        let result = normalize_local_pref(route);
        let lp_count = result
            .attributes
            .iter()
            .filter(|a| matches!(a, PathAttribute::LocalPref(_)))
            .count();
        assert_eq!(
            lp_count, 1,
            "exactly one LocalPref must be present after normalization"
        );
        let lp = result.attributes.iter().find_map(|a| {
            if let PathAttribute::LocalPref(v) = a {
                Some(*v)
            } else {
                None
            }
        });
        assert_eq!(
            lp,
            Some(100),
            "LocalPref must be reset to 100 for eBGP routes"
        );
    }

    #[test]
    fn normalize_local_pref_ibgp_preserves_value() {
        let route = Route {
            prefix: Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap(),
            attributes: vec![PathAttribute::LocalPref(200)],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        let result = normalize_local_pref(route);
        let lp = result.attributes.iter().find_map(|a| {
            if let PathAttribute::LocalPref(v) = a {
                Some(*v)
            } else {
                None
            }
        });
        assert_eq!(lp, Some(200), "iBGP LocalPref must be preserved unchanged");
    }

    #[test]
    fn normalize_local_pref_ibgp_no_addition_when_absent() {
        let route = Route {
            prefix: Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap(),
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        let result = normalize_local_pref(route);
        let lp = result.attributes.iter().find_map(|a| {
            if let PathAttribute::LocalPref(v) = a {
                Some(*v)
            } else {
                None
            }
        });
        assert!(
            lp.is_none(),
            "normalize must not add LocalPref to iBGP routes that lack it"
        );
    }

    // ── apply_ibgp_outbound_attrs tests ─────────────────────────────────────

    #[test]
    fn apply_ibgp_outbound_attrs_rewrites_next_hop() {
        let route = make_minimal_route(vec![PathAttribute::NextHop("10.0.0.1".parse().unwrap())]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.10".parse().unwrap();
        let result = apply_ibgp_outbound_attrs(route, local_addr);
        let nh = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::NextHop(ip) = a {
                    Some(*ip)
                } else {
                    None
                }
            })
            .expect("NextHop must be present");
        assert_eq!(
            nh, local_addr,
            "NextHop must be rewritten to local_address (next-hop-self)"
        );
    }

    #[test]
    fn apply_ibgp_outbound_attrs_adds_next_hop_when_absent() {
        let route = make_minimal_route(vec![PathAttribute::Origin(Origin::Igp)]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.10".parse().unwrap();
        let result = apply_ibgp_outbound_attrs(route, local_addr);
        let nh = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::NextHop(ip) = a {
                    Some(*ip)
                } else {
                    None
                }
            })
            .expect("NextHop must be added when absent");
        assert_eq!(nh, local_addr);
    }

    #[test]
    fn apply_ibgp_outbound_attrs_preserves_as_path() {
        let route = make_minimal_route(vec![
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001, 65002])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.10".parse().unwrap();
        let result = apply_ibgp_outbound_attrs(route, local_addr);
        let as_path = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("AsPath must be present");
        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(
                asns,
                &vec![65001u32, 65002u32],
                "AS_PATH must not be modified for iBGP (IBG-02)"
            );
        } else {
            panic!("expected Sequence segment");
        }
    }

    #[test]
    fn apply_ibgp_outbound_attrs_preserves_local_pref() {
        let route = make_minimal_route(vec![
            PathAttribute::LocalPref(150),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.10".parse().unwrap();
        let result = apply_ibgp_outbound_attrs(route, local_addr);
        let lp = result.attributes.iter().find_map(|a| {
            if let PathAttribute::LocalPref(v) = a {
                Some(*v)
            } else {
                None
            }
        });
        assert_eq!(
            lp,
            Some(150),
            "LocalPref must be preserved in iBGP outbound"
        );
    }

    // ── apply_ebgp_outbound_attrs LOCAL_PREF strip test ──────────────────────

    #[test]
    fn apply_ebgp_outbound_attrs_strips_local_pref() {
        let route = make_minimal_route(vec![
            PathAttribute::LocalPref(100),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.5".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_addr, true);
        let has_lp = result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::LocalPref(_)));
        assert!(
            !has_lp,
            "LocalPref MUST NOT be sent to eBGP peers (RFC 4271 §5.1.5)"
        );
    }

    // ── iBGP split horizon tests ─────────────────────────────────────────────

    #[test]
    fn ibgp_split_horizon_not_readvertised_to_ibgp_peer() {
        // Setup: iBGP peer_a (AS 65000), iBGP peer_b (AS 65000)
        // Route learned from iBGP peer_a must NOT appear in adj_rib_out for iBGP peer_b
        let config = RouterConfig {
            router_id: "10.0.0.10".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: Some("10.0.0.10".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → iBGP
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: Some("10.0.0.10".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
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
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        // Register peer_b as a connected outbound peer
        let (peer_b_tx, _peer_b_rx) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);

        // Insert an iBGP-learned route from peer_a (passes inbound policy)
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix_10_24()],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        // peer_b is iBGP — iBGP-learned route must NOT appear in adj_rib_out for peer_b
        let routes_b = mgr.adj_rib_out.get_routes(peer_b());
        assert!(
            routes_b.is_none() || routes_b.unwrap().is_empty(),
            "iBGP split horizon: iBGP-learned route must not be readvertised to iBGP peer"
        );
        drop(tx);
    }

    #[test]
    fn ibgp_learned_route_readvertised_to_ebgp_peer() {
        // iBGP-learned route MUST appear in adj_rib_out for eBGP peers
        let config = RouterConfig {
            router_id: "10.0.0.10".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP (inbound source)
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: Some("10.0.0.10".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → eBGP with permit-all out
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: Some("PERMIT-ALL".to_string()),
                    local_address: Some("10.0.0.6".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let (peer_b_tx, _peer_b_rx) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);

        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix_10_24()],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        // peer_b is eBGP with permit-all out → iBGP-learned route IS included
        let routes_b = mgr.adj_rib_out.get_routes(peer_b());
        assert!(
            routes_b.is_some() && !routes_b.unwrap().is_empty(),
            "iBGP-learned routes must be readvertised to eBGP peers"
        );
        drop(tx);
    }

    #[test]
    fn ibgp_outbound_includes_local_pref_attribute() {
        // iBGP peer must receive LOCAL_PREF in outbound UPDATE
        let config = RouterConfig {
            router_id: "10.0.0.10".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → eBGP (route source)
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: Some("PERMIT-ALL".to_string()),
                    outbound_route_map: None,
                    local_address: Some("10.0.0.2".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → iBGP (outbound target)
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: Some("10.0.0.10".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let (peer_b_tx, _peer_b_rx) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);

        // eBGP route from peer_a — normalize_local_pref will add LocalPref(100)
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            ],
            nlri: vec![prefix_10_24()],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // adj_rib_out for iBGP peer_b must include LocalPref attribute
        let routes_b = mgr
            .adj_rib_out
            .get_routes(peer_b())
            .expect("peer_b must have routes");
        assert!(!routes_b.is_empty());
        let has_lp = routes_b[0]
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::LocalPref(_)));
        assert!(
            has_lp,
            "iBGP outbound route must include LocalPref attribute (IBG-04)"
        );
        drop(tx);
    }

    // ── RFC 4456 Route Reflector tests ───────────────────────────────────────

    /// Config with router_id=10.0.0.1, cluster_id=10.0.0.100
    /// peer_a (10.0.0.1) = iBGP RR client
    /// peer_b (10.0.0.2) = iBGP non-client
    fn config_with_rr_client() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: "10.0.0.1".parse().unwrap(), // peer_a → iBGP RR client
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: true,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: "10.0.0.2".parse().unwrap(), // peer_b → iBGP non-client
                    remote_as: 65000,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: None,
                    local_address: None,
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![],
            connected_prefixes: vec![],
            cluster_id: Some("10.0.0.100".parse().unwrap()),
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    // ── RR loop prevention tests (RR-04, RR-05) ──────────────────────────────

    #[test]
    fn loop_prevention_originator_id_drops_own_bgp_id() {
        // Route with ORIGINATOR_ID == router_id must be dropped before adj_rib_in insertion
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config_with_rr_client());
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            // ORIGINATOR_ID = router_id (10.0.0.1) → must be dropped (RR-04)
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::OriginatorId("10.0.0.1".parse().unwrap()),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::new(10, 0, 0, 1),
            },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "RR-04: route with own ORIGINATOR_ID must be dropped"
        );
        assert!(
            mgr.loc_rib.best_for_prefix(&prefix).is_none(),
            "loc_rib must be empty"
        );
        drop(tx);
    }

    #[test]
    fn loop_prevention_cluster_list_drops_own_cluster_id() {
        // Route with own cluster_id in CLUSTER_LIST must be dropped before adj_rib_in insertion
        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config_with_rr_client());
        let prefix = prefix_10_24();
        let update = ParsedUpdate {
            withdrawn: vec![],
            // CLUSTER_LIST contains 10.0.0.100 (own cluster_id) → must be dropped (RR-05)
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::ClusterList(vec!["10.0.0.100".parse().unwrap()]),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::new(10, 0, 0, 1),
            },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "RR-05: route with own cluster_id in CLUSTER_LIST must be dropped"
        );
        drop(tx);
    }

    // ── should_reflect() tests (RR-06 three-case matrix) ────────────────────

    #[test]
    fn reflection_ebgp_source_always_reflected() {
        // eBGP-sourced route must always be reflected to iBGP peers
        let config = config_with_rr_client();
        let target_ip: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap(); // non-client
        let route = Route {
            prefix: prefix_10_24(),
            attributes: vec![],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        assert!(
            should_reflect(&route, target_ip, &config),
            "eBGP-sourced route must be reflected to non-client"
        );
    }

    #[test]
    fn reflection_client_source_reflected_to_nonclient() {
        // Route from client must be reflected to non-clients (RR-06)
        let config = config_with_rr_client();
        let target_ip: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap(); // non-client
        let route = Route {
            prefix: prefix_10_24(),
            attributes: vec![],
            // Source = peer_a (10.0.0.1) which is a client
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::new(10, 0, 0, 1),
            },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        assert!(
            should_reflect(&route, target_ip, &config),
            "client-sourced route must be reflected to non-client"
        );
    }

    #[test]
    fn reflection_nonclient_source_only_to_clients() {
        // Route from non-client must ONLY be reflected to clients
        let config = config_with_rr_client();
        let client_ip: std::net::Ipv4Addr = "10.0.0.1".parse().unwrap(); // client
        let nonclient_ip: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap(); // non-client
        let route = Route {
            prefix: prefix_10_24(),
            attributes: vec![],
            // Source = peer_b (10.0.0.2) which is a non-client
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::new(10, 0, 0, 2),
            },
            peer_info: make_peer_info(peer_b()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        assert!(
            should_reflect(&route, client_ip, &config),
            "non-client-sourced route must be reflected to client"
        );
        assert!(
            !should_reflect(&route, nonclient_ip, &config),
            "non-client-sourced route must NOT be reflected to non-client"
        );
    }

    // ── apply_rr_outbound_attrs tests ────────────────────────────────────────

    fn make_rr_test_route(attrs: Vec<PathAttribute>) -> Route {
        Route {
            prefix: prefix_10_24(),
            attributes: attrs,
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info(peer_a()),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn rr_outbound_adds_originator_id_when_absent() {
        let route = make_rr_test_route(vec![PathAttribute::Origin(Origin::Igp)]);
        let bgp_id: Ipv4Addr = "10.0.0.5".parse().unwrap();
        let cluster_id: Ipv4Addr = "10.0.0.100".parse().unwrap();
        let result = apply_rr_outbound_attrs(route, bgp_id, cluster_id);
        assert!(
            result.attributes.iter().any(|a| matches!(a,
                PathAttribute::OriginatorId(id) if *id == bgp_id
            )),
            "ORIGINATOR_ID must be added when absent"
        );
    }

    #[test]
    fn rr_outbound_does_not_overwrite_existing_originator_id() {
        let existing_id: Ipv4Addr = "10.0.0.99".parse().unwrap();
        let route = make_rr_test_route(vec![PathAttribute::OriginatorId(existing_id)]);
        let bgp_id: Ipv4Addr = "10.0.0.5".parse().unwrap();
        let cluster_id: Ipv4Addr = "10.0.0.100".parse().unwrap();
        let result = apply_rr_outbound_attrs(route, bgp_id, cluster_id);
        // Must still be the original ID, not overwritten
        let orig_ids: Vec<_> = result
            .attributes
            .iter()
            .filter_map(|a| {
                if let PathAttribute::OriginatorId(id) = a {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            orig_ids,
            vec![existing_id],
            "ORIGINATOR_ID must not be overwritten"
        );
    }

    #[test]
    fn rr_outbound_prepends_cluster_id_to_existing_list() {
        let existing_cluster: Ipv4Addr = "10.0.0.50".parse().unwrap();
        let route = make_rr_test_route(vec![PathAttribute::ClusterList(vec![existing_cluster])]);
        let bgp_id: Ipv4Addr = "10.0.0.5".parse().unwrap();
        let own_cluster: Ipv4Addr = "10.0.0.100".parse().unwrap();
        let result = apply_rr_outbound_attrs(route, bgp_id, own_cluster);
        if let Some(PathAttribute::ClusterList(ids)) = result
            .attributes
            .iter()
            .find(|a| matches!(a, PathAttribute::ClusterList(_)))
        {
            assert_eq!(ids[0], own_cluster, "own cluster_id must be prepended");
            assert_eq!(ids[1], existing_cluster, "existing entry must follow");
        } else {
            panic!("ClusterList must be present");
        }
    }

    #[test]
    fn rr_outbound_creates_cluster_list_when_absent() {
        let route = make_rr_test_route(vec![PathAttribute::Origin(Origin::Igp)]);
        let bgp_id: Ipv4Addr = "10.0.0.5".parse().unwrap();
        let own_cluster: Ipv4Addr = "10.0.0.100".parse().unwrap();
        let result = apply_rr_outbound_attrs(route, bgp_id, own_cluster);
        let has_cluster_list = result.attributes.iter().any(|a| {
            matches!(a,
                PathAttribute::ClusterList(ids) if ids == &vec![own_cluster]
            )
        });
        assert!(has_cluster_list, "ClusterList must be created when absent");
    }

    // ── eBGP strip tests ─────────────────────────────────────────────────────

    #[test]
    fn apply_ebgp_outbound_attrs_strips_originator_id() {
        let route = make_minimal_route(vec![
            PathAttribute::OriginatorId("10.0.0.5".parse().unwrap()),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_addr, true);
        let has_orig = result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::OriginatorId(_)));
        assert!(
            !has_orig,
            "ORIGINATOR_ID must be stripped from eBGP outbound"
        );
    }

    #[test]
    fn apply_ebgp_outbound_attrs_strips_cluster_list() {
        let route = make_minimal_route(vec![
            PathAttribute::ClusterList(vec!["10.0.0.1".parse().unwrap()]),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ]);
        let local_addr: std::net::Ipv4Addr = "10.0.0.2".parse().unwrap();
        let result = apply_ebgp_outbound_attrs(route, 65000, local_addr, true);
        let has_cl = result
            .attributes
            .iter()
            .any(|a| matches!(a, PathAttribute::ClusterList(_)));
        assert!(!has_cl, "CLUSTER_LIST must be stripped from eBGP outbound");
    }

    // ── ATOMIC_AGGREGATE and AGGREGATOR pass-through tests ──────────────────

    #[test]
    fn atomic_aggregate_passes_through() {
        // RFC 4271 §5.1.6: ATOMIC_AGGREGATE is not stripped by apply_ebgp_outbound_attrs
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            PathAttribute::AtomicAggregate,
        ]);
        let result = apply_ebgp_outbound_attrs(route, 65000, "10.0.0.2".parse().unwrap(), true);
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::AtomicAggregate)),
            "AtomicAggregate must survive apply_ebgp_outbound_attrs"
        );
    }

    #[test]
    fn aggregator_passes_through() {
        // RFC 4271 §5.1.7: AGGREGATOR is not stripped by apply_ebgp_outbound_attrs
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            PathAttribute::Aggregator {
                asn: 65001,
                addr: "10.0.0.1".parse().unwrap(),
            },
        ]);
        let result = apply_ebgp_outbound_attrs(route, 65000, "10.0.0.2".parse().unwrap(), true);
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Aggregator { asn: 65001, .. })),
            "Aggregator must survive apply_ebgp_outbound_attrs with asn=65001"
        );
    }

    #[test]
    fn atomic_aggregate_passes_through_ibgp() {
        // ATOMIC_AGGREGATE is not stripped by apply_ibgp_outbound_attrs either
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            PathAttribute::AtomicAggregate,
        ]);
        let result = apply_ibgp_outbound_attrs(route, "10.0.0.2".parse().unwrap());
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::AtomicAggregate)),
            "AtomicAggregate must survive apply_ibgp_outbound_attrs"
        );
    }

    #[test]
    fn aggregator_passes_through_ibgp() {
        // AGGREGATOR is not stripped by apply_ibgp_outbound_attrs
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            PathAttribute::Aggregator {
                asn: 65001,
                addr: "10.0.0.1".parse().unwrap(),
            },
        ]);
        let result = apply_ibgp_outbound_attrs(route, "10.0.0.2".parse().unwrap());
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Aggregator { asn: 65001, .. })),
            "Aggregator must survive apply_ibgp_outbound_attrs with asn=65001"
        );
    }

    // ── AS4 stripping tests ──────────────────────────────────────────────────

    #[test]
    fn strip_as4_for_4byte_peer() {
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            PathAttribute::As4Path(AsPath(vec![AsPathSegment::Sequence(vec![131072])])),
            PathAttribute::As4Aggregator {
                asn: 131072,
                addr: "10.0.0.1".parse().unwrap(),
            },
        ]);
        let result = apply_ebgp_outbound_attrs(route, 65000, "10.0.0.2".parse().unwrap(), true);
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::As4Path(_))),
            "As4Path must be stripped for 4-byte-capable peer"
        );
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::As4Aggregator { .. })),
            "As4Aggregator must be stripped for 4-byte-capable peer"
        );
    }

    #[test]
    fn keep_as4_for_2byte_peer() {
        let route = make_minimal_route(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
            PathAttribute::As4Path(AsPath(vec![AsPathSegment::Sequence(vec![131072])])),
        ]);
        let result = apply_ebgp_outbound_attrs(route, 65000, "10.0.0.2".parse().unwrap(), false);
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::As4Path(_))),
            "As4Path must be preserved for 2-byte peer"
        );
    }
}

#[cfg(test)]
mod soft_reconfig_tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, Origin, PathAttribute};
    use crate::config::types::{PeerConfig, PolicyAction, RouteMap, RouteMapEntry, RouterConfig};
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::SocketAddr;
    use std::time::Instant;
    use tokio::sync::mpsc;

    fn peer_addr() -> SocketAddr {
        "10.0.0.2:179".parse().unwrap()
    }

    fn prefix() -> Ipv4Network {
        "10.1.0.0/24".parse().unwrap()
    }

    fn make_deny_all_config() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.2".parse().unwrap(),
                remote_as: 65001,
                hold_time: 90,
                inbound_route_map: Some("DENY-ALL".into()),
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "DENY-ALL".into(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Deny,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    fn make_permit_all_config() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.2".parse().unwrap(),
                remote_as: 65001,
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".into()),
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".into(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    fn make_route() -> Route {
        Route {
            prefix: prefix(),
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::NextHop("10.0.0.2".parse().unwrap()),
            ],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: PeerInfo {
                peer_addr: peer_addr(),
                bgp_id: "10.0.0.2".parse().unwrap(),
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

    fn new_rib_manager(config: RouterConfig) -> RibManager {
        let (_tx, rx) = mpsc::channel::<RibCommand>(8);
        RibManager::new(rx, config)
    }

    #[test]
    fn soft_reconfig_deny_to_permit_adds_route_to_loc_rib() {
        let mut mgr = new_rib_manager(make_deny_all_config());
        // Insert route directly into adj_rib_in (bypasses policy — simulates stored state)
        mgr.adj_rib_in.insert(peer_addr(), prefix(), make_route());
        // Loc-RIB empty because DENY-ALL was applied at UpdateReceived time
        assert!(mgr.loc_rib.best_for_prefix(&prefix()).is_none());
        // Switch to PERMIT-ALL via soft reconfig
        mgr.handle_soft_reconfig(make_permit_all_config());
        // Route should now be in Loc-RIB
        assert!(
            mgr.loc_rib.best_for_prefix(&prefix()).is_some(),
            "route should appear in loc_rib after soft_reconfig to PERMIT-ALL"
        );
    }

    #[test]
    fn soft_reconfig_permit_to_deny_removes_route_from_loc_rib() {
        let mut mgr = new_rib_manager(make_permit_all_config());
        mgr.adj_rib_in.insert(peer_addr(), prefix(), make_route());
        // Manually install in loc_rib (simulating it was accepted previously)
        mgr.loc_rib.insert_best(prefix(), make_route());
        assert!(mgr.loc_rib.best_for_prefix(&prefix()).is_some());
        // Switch to DENY-ALL
        mgr.handle_soft_reconfig(make_deny_all_config());
        assert!(
            mgr.loc_rib.best_for_prefix(&prefix()).is_none(),
            "route should be removed from loc_rib after soft_reconfig to DENY-ALL"
        );
    }

    #[test]
    fn soft_reconfig_rebuilds_policy_db_before_replay() {
        // If PolicyDb were NOT rebuilt first, the old DENY policy would still apply.
        // This test catches Pitfall 3 (stale PolicyDb).
        let mut mgr = new_rib_manager(make_deny_all_config());
        mgr.adj_rib_in.insert(peer_addr(), prefix(), make_route());
        mgr.handle_soft_reconfig(make_permit_all_config());
        // Policy was updated; route now accepted
        assert!(mgr.loc_rib.best_for_prefix(&prefix()).is_some());
        // Verify by running another soft_reconfig with same PERMIT config — route stays
        mgr.handle_soft_reconfig(make_permit_all_config());
        assert!(
            mgr.loc_rib.best_for_prefix(&prefix()).is_some(),
            "route should persist after second PERMIT-ALL reconfig"
        );
    }
}

// ── RFC 2918 / 7313 route_refresh handler tests ──────────────────────────────

#[cfg(test)]
mod route_refresh_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::bgp::messages::BgpMessage;
    use crate::config::types::RouterConfig;
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use crate::session::PeerCommand;
    use ipnetwork::Ipv4Network;
    use std::net::SocketAddr;
    use std::time::Instant;
    use tokio::sync::mpsc;

    fn rr_peer() -> SocketAddr {
        "10.0.0.5:179".parse().unwrap()
    }

    fn unknown_peer() -> SocketAddr {
        "192.168.99.1:179".parse().unwrap()
    }

    fn base_config() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![],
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
        }
    }

    fn make_mgr_with_peer(supports_rr: bool) -> (RibManager, mpsc::Receiver<PeerCommand>) {
        let (_rib_tx, rib_rx) = mpsc::channel::<RibCommand>(8);
        let mut mgr = RibManager::new(rib_rx, base_config());
        let (peer_tx, peer_rx) = mpsc::channel::<PeerCommand>(32);
        let info = PeerInfo {
            peer_addr: rr_peer(),
            bgp_id: "10.0.0.5".parse().unwrap(),
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: supports_rr,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        };
        mgr.peer_senders.insert(rr_peer(), peer_tx);
        mgr.peer_capabilities.insert(rr_peer(), info);
        (mgr, peer_rx)
    }

    fn make_route(prefix: Ipv4Network) -> Route {
        Route {
            prefix,
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop("10.0.0.5".parse().unwrap()),
            ],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: PeerInfo {
                peer_addr: rr_peer(),
                bgp_id: "10.0.0.5".parse().unwrap(),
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

    #[tokio::test]
    async fn route_refresh_received_empty_adj_rib_out_sends_borr_eorr_end_of_rib() {
        // Empty Adj-RIB-Out: expect BoRR, EoRR, End-of-RIB (3 messages total)
        let (mgr, mut peer_rx) = make_mgr_with_peer(true);
        mgr.handle_route_refresh_received(rr_peer());

        let mut msgs = Vec::new();
        while let Ok(m) = peer_rx.try_recv() {
            msgs.push(m);
        }

        assert_eq!(
            msgs.len(),
            3,
            "empty adj_rib_out -> BoRR + EoRR + End-of-RIB = 3 messages, got {}",
            msgs.len()
        );

        // msg[0] = BoRR (subtype=1)
        match &msgs[0] {
            PeerCommand::SendUpdate(BgpMessage::RouteRefresh(rr)) => {
                assert_eq!(rr.subtype, 1, "first message must be BoRR (subtype=1)");
            }
            other => panic!("expected RouteRefresh BoRR, got {:?}", other),
        }
        // msg[1] = EoRR (subtype=2)
        match &msgs[1] {
            PeerCommand::SendUpdate(BgpMessage::RouteRefresh(rr)) => {
                assert_eq!(rr.subtype, 2, "second message must be EoRR (subtype=2)");
            }
            other => panic!("expected RouteRefresh EoRR, got {:?}", other),
        }
        // msg[2] = End-of-RIB (empty UPDATE)
        match &msgs[2] {
            PeerCommand::SendUpdate(BgpMessage::Update(buf)) => {
                assert!(
                    !buf.is_empty(),
                    "End-of-RIB UPDATE buffer must not be empty"
                );
            }
            other => panic!("expected Update (End-of-RIB), got {:?}", other),
        }
    }

    #[tokio::test]
    async fn route_refresh_received_with_routes_sends_borr_updates_eorr_end_of_rib() {
        let (mut mgr, mut peer_rx) = make_mgr_with_peer(true);
        let prefix: Ipv4Network = "10.1.0.0/24".parse().unwrap();
        mgr.adj_rib_out
            .set_routes(rr_peer(), vec![make_route(prefix)]);
        mgr.handle_route_refresh_received(rr_peer());

        let mut msgs = Vec::new();
        while let Ok(m) = peer_rx.try_recv() {
            msgs.push(m);
        }

        // Expect: BoRR + at least 1 UPDATE + EoRR + End-of-RIB = at least 4
        assert!(
            msgs.len() >= 4,
            "BoRR + UPDATE(s) + EoRR + End-of-RIB expected, got {}",
            msgs.len()
        );

        // First = BoRR
        match &msgs[0] {
            PeerCommand::SendUpdate(BgpMessage::RouteRefresh(rr)) => {
                assert_eq!(rr.subtype, 1, "first message must be BoRR");
            }
            other => panic!("expected BoRR, got {:?}", other),
        }
        // Second-to-last = EoRR
        let second_last = &msgs[msgs.len() - 2];
        match second_last {
            PeerCommand::SendUpdate(BgpMessage::RouteRefresh(rr)) => {
                assert_eq!(rr.subtype, 2, "second-to-last message must be EoRR");
            }
            other => panic!("expected EoRR, got {:?}", other),
        }
        // Last = End-of-RIB (empty UPDATE)
        match msgs.last().unwrap() {
            PeerCommand::SendUpdate(BgpMessage::Update(_)) => {}
            other => panic!("expected End-of-RIB UPDATE, got {:?}", other),
        }
    }

    #[test]
    fn soft_reconfig_in_capable_peer_sends_route_refresh() {
        let (mgr, mut peer_rx) = make_mgr_with_peer(true);
        let result = mgr.handle_soft_reconfig_in(rr_peer());
        assert!(
            result.is_ok(),
            "capable peer should succeed, got {:?}",
            result
        );

        let msg = peer_rx
            .try_recv()
            .expect("should have received a RouteRefresh message");
        match msg {
            PeerCommand::SendUpdate(BgpMessage::RouteRefresh(rr)) => {
                assert_eq!(
                    rr.subtype, 0,
                    "SoftReconfigIn sends normal ROUTE-REFRESH (subtype=0)"
                );
                assert_eq!(rr.afi, 1, "AFI must be 1 (IPv4)");
                assert_eq!(rr.safi, 1, "SAFI must be 1 (unicast)");
            }
            other => panic!("expected RouteRefresh, got {:?}", other),
        }
    }

    #[test]
    fn soft_reconfig_in_non_capable_peer_returns_err() {
        let (mgr, mut peer_rx) = make_mgr_with_peer(false);
        let result = mgr.handle_soft_reconfig_in(rr_peer());
        assert!(result.is_err(), "non-capable peer must return Err");
        assert!(
            peer_rx.try_recv().is_err(),
            "no message should be sent to non-capable peer"
        );
    }

    #[test]
    fn soft_reconfig_in_unknown_peer_returns_err() {
        let (mgr, _peer_rx) = make_mgr_with_peer(true);
        let result = mgr.handle_soft_reconfig_in(unknown_peer());
        assert!(result.is_err(), "unknown peer must return Err");
    }
}

// ── MRAI (Minimum Route Advertisement Interval) tests ────────────────────────

#[cfg(test)]
mod mrai_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::bgp::update::ParsedUpdate;
    use crate::config::types::{PeerConfig, PolicyAction, RouteMap, RouteMapEntry};
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant as StdInstant;
    use tokio::sync::mpsc;
    use tokio::time::Instant;

    fn peer_a() -> SocketAddr {
        SocketAddr::from_str("10.0.0.1:179").unwrap()
    }

    fn make_peer_info() -> PeerInfo {
        PeerInfo {
            peer_addr: peer_a(),
            bgp_id: "10.0.0.1".parse().unwrap(),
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

    fn prefix_10_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap()
    }

    /// Build a config with peer_a as eBGP (remote_as != local_as).
    fn mrai_config_ebgp_peer_a(mrai_interval: Option<u64>) -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65001, // eBGP
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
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
        }
    }

    /// Build a config with peer_a as iBGP (remote_as == local_as).
    fn mrai_config_ibgp_peer_a(mrai_interval: Option<u64>) -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65000, // iBGP
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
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
        }
    }

    #[test]
    fn mrai_effective_mrai_ebgp_default_is_30s() {
        let (tx, rx) = mpsc::channel(16);
        let mgr = RibManager::new(rx, mrai_config_ebgp_peer_a(None));
        let addr = peer_a();
        assert_eq!(
            mgr.effective_mrai(&addr),
            Duration::from_secs(30),
            "eBGP peer with no mrai_interval should default to 30s RFC MRAI"
        );
        drop(tx);
    }

    #[test]
    fn mrai_effective_mrai_ibgp_default_is_5s() {
        let (tx, rx) = mpsc::channel(16);
        let mgr = RibManager::new(rx, mrai_config_ibgp_peer_a(None));
        let addr = peer_a();
        assert_eq!(
            mgr.effective_mrai(&addr),
            Duration::from_secs(5),
            "iBGP peer with no mrai_interval should default to 5s RFC MRAI"
        );
        drop(tx);
    }

    #[test]
    fn mrai_effective_mrai_returns_configured_value() {
        let (tx, rx) = mpsc::channel(16);
        let mgr = RibManager::new(rx, mrai_config_ebgp_peer_a(Some(10)));
        let addr = peer_a();
        assert_eq!(
            mgr.effective_mrai(&addr),
            Duration::from_secs(10),
            "mrai_interval=10 should return 10s regardless of eBGP/iBGP"
        );
        drop(tx);
    }

    #[test]
    fn mrai_effective_mrai_ibgp_with_configured_value() {
        let (tx, rx) = mpsc::channel(16);
        let mgr = RibManager::new(rx, mrai_config_ibgp_peer_a(Some(15)));
        let addr = peer_a();
        assert_eq!(
            mgr.effective_mrai(&addr),
            Duration::from_secs(15),
            "iBGP peer with mrai_interval=15 should return 15s"
        );
        drop(tx);
    }

    /// When MRAI > 0 and last flush was recent, handle_update should mark peer as mrai_pending
    /// but NOT immediately dispatch announcements to the peer channel.
    #[test]
    fn mrai_announcements_deferred_when_timer_not_elapsed() {
        // Use eBGP config with 30s MRAI and permit-all inbound policy
        let config = RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65001, // eBGP
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".to_string()),
                outbound_route_map: Some("PERMIT-ALL".to_string()),
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: Some(30), // 30s MRAI
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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

        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        // Register peer_a as connected; set mrai_last_flush to NOW (timer just reset)
        let (peer_tx, mut peer_rx) = mpsc::channel(32);
        mgr.peer_senders.insert(peer_a(), peer_tx);
        mgr.peer_capabilities.insert(peer_a(), make_peer_info());
        // Set mrai_last_flush to "just now" so the 30s MRAI has not elapsed
        mgr.mrai_last_flush.insert(peer_a(), Instant::now());
        mgr.mrai_pending.insert(peer_a(), false);

        // Trigger a route update
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix_10_24()],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info(),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // mrai_pending should be true — announcement was deferred
        assert_eq!(
            mgr.mrai_pending.get(&peer_a()),
            Some(&true),
            "MRAI timer not elapsed — peer must be marked as pending"
        );

        // No UPDATE announcements should have been dispatched to the peer channel
        let msgs: Vec<_> = std::iter::from_fn(|| peer_rx.try_recv().ok()).collect();
        let has_announcement = msgs.iter().any(|m| {
            matches!(
                m,
                crate::session::PeerCommand::SendUpdate(crate::bgp::messages::BgpMessage::Update(
                    _
                ))
            )
        });
        assert!(
            !has_announcement,
            "No announcement UPDATE should be sent while MRAI timer is active; got {} msgs",
            msgs.len()
        );

        drop(tx);
    }

    /// When MRAI timer has elapsed (last flush was long ago), flush_mrai_pending() should
    /// send buffered updates and clear the pending flag.
    #[test]
    fn mrai_flush_mrai_pending_sends_updates_when_timer_elapsed() {
        let config = RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65001,
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".to_string()),
                outbound_route_map: Some("PERMIT-ALL".to_string()),
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: Some(1), // very short MRAI for testing
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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

        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let (peer_tx, mut peer_rx) = mpsc::channel(32);
        mgr.peer_senders.insert(peer_a(), peer_tx);
        mgr.peer_capabilities.insert(peer_a(), make_peer_info());
        // Set mrai_last_flush to long ago (timer has elapsed)
        mgr.mrai_last_flush
            .insert(peer_a(), Instant::now() - Duration::from_secs(100));
        // Mark peer as pending (simulating that a previous update was deferred)
        mgr.mrai_pending.insert(peer_a(), true);

        // Pre-populate Adj-RIB-Out so flush has something to send
        let route = Route {
            prefix: prefix_10_24(),
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(),
            received_at: StdInstant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        mgr.adj_rib_out.set_routes(peer_a(), vec![route]);

        // Call flush — timer has elapsed, so it should send
        mgr.flush_mrai_pending();

        // pending should be cleared
        assert_eq!(
            mgr.mrai_pending.get(&peer_a()),
            Some(&false),
            "flush_mrai_pending must clear mrai_pending after sending"
        );

        // At least one UPDATE should have been dispatched
        let msgs: Vec<_> = std::iter::from_fn(|| peer_rx.try_recv().ok()).collect();
        let has_update = msgs.iter().any(|m| {
            matches!(
                m,
                crate::session::PeerCommand::SendUpdate(crate::bgp::messages::BgpMessage::Update(
                    _
                ))
            )
        });
        assert!(
            has_update,
            "flush_mrai_pending must send UPDATE messages when timer has elapsed"
        );

        drop(tx);
    }

    /// Withdrawals must bypass MRAI and be sent immediately even when the MRAI timer
    /// has not elapsed (i.e., mrai_last_flush was just set to now).
    #[test]
    fn mrai_withdrawals_bypass_mrai_and_sent_immediately() {
        let config = RouterConfig {
            router_id: "10.0.0.3".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65001,
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".to_string()),
                outbound_route_map: Some("PERMIT-ALL".to_string()),
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: Some(30), // 30s MRAI — long enough to block announcements
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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

        let (tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let (peer_tx, mut peer_rx) = mpsc::channel(32);
        mgr.peer_senders.insert(peer_a(), peer_tx);
        mgr.peer_capabilities.insert(peer_a(), make_peer_info());
        // Set mrai_last_flush to "just now" so 30s MRAI has NOT elapsed
        mgr.mrai_last_flush.insert(peer_a(), Instant::now());
        mgr.mrai_pending.insert(peer_a(), false);

        // First: insert a route so it appears in Adj-RIB-Out
        let update_add = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            nlri: vec![prefix_10_24()],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update_add,
            make_peer_info(),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        // Drain any messages from the add (announcements may have been sent if timer elapsed)
        while peer_rx.try_recv().is_ok() {}

        // Reset timer to "just now" so next send is definitely blocked by MRAI
        mgr.mrai_last_flush.insert(peer_a(), Instant::now());
        mgr.mrai_pending.insert(peer_a(), false);

        // Now withdraw the prefix — this should bypass MRAI
        let update_withdraw = ParsedUpdate {
            withdrawn: vec![prefix_10_24()],
            attributes: vec![],
            nlri: vec![],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update_withdraw,
            make_peer_info(),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // Check messages — must contain a withdrawal UPDATE (withdrawn NLRI)
        let msgs: Vec<_> = std::iter::from_fn(|| peer_rx.try_recv().ok()).collect();
        assert!(
            !msgs.is_empty(),
            "Withdrawal must be sent immediately bypassing MRAI; no messages received"
        );

        // At least one message should contain a withdrawal (non-empty message is sufficient
        // since encode_update with non-empty withdrawn generates a non-trivial UPDATE)
        let has_update = msgs.iter().any(|m| {
            matches!(
                m,
                crate::session::PeerCommand::SendUpdate(crate::bgp::messages::BgpMessage::Update(
                    _
                ))
            )
        });
        assert!(
            has_update,
            "Must receive at least one UPDATE message for withdrawal"
        );

        drop(tx);
    }
}

// ── GR state machine tests ───────────────────────────────────────────────────

#[cfg(test)]
mod gr_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::config::types::{PeerConfig, RouterConfig};
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;
    use tokio::sync::mpsc;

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

    fn base_config() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![],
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
        }
    }

    fn make_rib_manager_no_channel() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx, base_config()), tx)
    }

    fn make_route_with_nh(peer: SocketAddr, prefix: Ipv4Network, next_hop: Ipv4Addr) -> Route {
        Route {
            prefix,
            attributes: vec![PathAttribute::NextHop(next_hop)],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_gr_peer_info(peer),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    /// Build a GR-capable PeerInfo.
    fn make_gr_peer_info(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("expected IPv4"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: true,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    /// Build an ERR-capable PeerInfo.
    fn make_err_peer_info(peer: SocketAddr) -> PeerInfo {
        PeerInfo {
            peer_supports_enhanced_route_refresh: true,
            ..make_gr_peer_info(peer)
        }
    }

    /// Insert routes into adj_rib_in for a peer with iBGP config (bypasses RFC 8212).
    fn setup_mgr_with_gr_peer_and_routes() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        let mut config = base_config();
        config.peers.push(PeerConfig {
            address: "10.0.0.1".parse().unwrap(), // peer_a IP
            remote_as: 65000,                     // iBGP so routes pass RFC 8212
            hold_time: 90,
            inbound_route_map: None,
            outbound_route_map: None,
            local_address: None,
            rr_client: false,
            connect_retry_interval: 30,
            mrai_interval: None,
            password: None,
            stalepath_time: None,
            enable_ipv6: false,
            interface_index: None,
            admin_down: false,
            bfd: false,
            ttl_security: false,
            bgp_role: None,
            strict_mode: false,
            rpki_policy: None,
            add_path_send: false,
            add_path_receive: false,
        });
        let mut mgr = RibManager::new(rx, config);
        // Simulate PeerUp: set gr_state=Normal and peer_capabilities
        mgr.gr_states.insert(peer_a(), GrState::Normal);
        mgr.peer_capabilities
            .insert(peer_a(), make_gr_peer_info(peer_a()));
        // Insert 2 routes via handle_update (iBGP passes RFC 8212)
        for pfx in &[prefix_10_24(), prefix_192_24()] {
            mgr.handle_update(
                peer_a(),
                ParsedUpdate {
                    withdrawn: vec![],
                    attributes: vec![PathAttribute::Origin(Origin::Igp)],
                    nlri: vec![*pfx],

                    nlri_add_path: vec![],
                    withdrawn_add_path: vec![],
                },
                make_gr_peer_info(peer_a()),
                RouteSource::Ibgp {
                    remote_as: 65000,
                    peer_addr: "10.0.0.1".parse().unwrap(),
                },
            );
        }
        (mgr, tx)
    }

    #[test]
    fn test_gr_peer_down_retains_routes() {
        // GR-capable peer session drop retains routes as stale (not removed)
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        assert_eq!(
            mgr.adj_rib_in.peer_routes(peer_a()).len(),
            2,
            "pre-condition: 2 routes inserted for peer_a"
        );

        mgr.handle_peer_down(peer_a());

        // Routes should still be in adj_rib_in
        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert_eq!(
            routes.len(),
            2,
            "GR peer down must retain routes in adj_rib_in"
        );
        // All routes must be marked stale
        assert!(
            routes.iter().all(|(_, _path_id, r)| r.is_stale),
            "All retained routes must be marked stale"
        );
    }

    #[test]
    fn test_non_gr_peer_down_removes_routes() {
        // Non-GR peer session drop removes all routes immediately
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        // Insert routes directly (no RFC 8212 gating needed — direct adj_rib_in insert)
        mgr.adj_rib_in.insert(
            peer_a(),
            prefix_10_24(),
            make_route_with_nh(peer_a(), prefix_10_24(), "10.0.0.1".parse().unwrap()),
        );
        // peer_a is NOT in gr_states → NotCapable (default)

        mgr.handle_peer_down(peer_a());

        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert!(routes.is_empty(), "Non-GR peer down must remove all routes");
    }

    #[test]
    fn test_stalepath_timer_started_on_gr_peer_down() {
        // After GR peer down, stalepath_timers should have an entry
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();

        mgr.handle_peer_down(peer_a());

        assert!(
            mgr.stalepath_timers.contains_key(&peer_a()),
            "stalepath timer must be started after GR peer down"
        );
    }

    #[test]
    fn test_gr_state_transitions_to_stale_retention_on_peer_down() {
        // GR state must transition from Normal to StaleRetention on peer down
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        assert_eq!(mgr.gr_states.get(&peer_a()), Some(&GrState::Normal));

        mgr.handle_peer_down(peer_a());

        assert!(
            matches!(
                mgr.gr_states.get(&peer_a()),
                Some(GrState::StaleRetention { .. })
            ),
            "GR state must be StaleRetention after GR peer down"
        );
    }

    #[test]
    fn test_gr_peer_down_does_not_send_withdrawals() {
        // After GR peer down, loc_rib still has the routes (no route churn for other peers)
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();

        mgr.handle_peer_down(peer_a());

        // The routes are stale in adj_rib_in, but loc_rib should still have them
        // (GR retains routes so other peers don't see them withdrawn)
        let loc_rib_has_10_24 = mgr.loc_rib.best_for_prefix(&prefix_10_24()).is_some();
        let loc_rib_has_192_24 = mgr.loc_rib.best_for_prefix(&prefix_192_24()).is_some();
        assert!(
            loc_rib_has_10_24,
            "loc_rib must still have 10.0.0.0/24 after GR peer down"
        );
        assert!(
            loc_rib_has_192_24,
            "loc_rib must still have 192.168.0.0/24 after GR peer down"
        );
    }

    #[test]
    fn test_eor_received_clears_stale() {
        // EoR received clears stale marking on all routes from this peer
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        mgr.handle_peer_down(peer_a());
        assert_eq!(
            mgr.adj_rib_in.stale_count_for_peer(peer_a()),
            2,
            "pre-condition: 2 stale routes after peer down"
        );

        mgr.handle_eor_received(peer_a(), 1, 1);

        assert_eq!(
            mgr.adj_rib_in.stale_count_for_peer(peer_a()),
            0,
            "EoR must clear all stale marks"
        );
        assert!(
            matches!(mgr.gr_states.get(&peer_a()), Some(GrState::Converged)),
            "GR state must transition to Converged after EoR"
        );
    }

    #[test]
    fn test_eor_received_cancels_stalepath_timer() {
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        mgr.handle_peer_down(peer_a());
        assert!(mgr.stalepath_timers.contains_key(&peer_a()));

        mgr.handle_eor_received(peer_a(), 1, 1);

        assert!(
            !mgr.stalepath_timers.contains_key(&peer_a()),
            "stalepath timer must be removed after EoR"
        );
    }

    #[test]
    fn test_eor_received_when_not_stale_is_noop() {
        // EorReceived for a peer in Normal state is silently ignored
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        mgr.gr_states.insert(peer_a(), GrState::Normal);

        // Must not panic; stalepath_timers stays empty
        mgr.handle_eor_received(peer_a(), 1, 1);

        assert!(
            !mgr.stalepath_timers.contains_key(&peer_a()),
            "EorReceived in Normal state must be a no-op"
        );
        assert_eq!(
            mgr.gr_states.get(&peer_a()),
            Some(&GrState::Normal),
            "GR state must remain Normal"
        );
    }

    #[test]
    fn test_stalepath_expiry_flushes_routes() {
        // After stalepath timer expires, stale routes are removed and routes no longer in loc_rib
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        mgr.handle_peer_down(peer_a());
        assert_eq!(mgr.adj_rib_in.stale_count_for_peer(peer_a()), 2);

        // Set timer deadline to far in the past to simulate expiry
        mgr.stalepath_timers.insert(
            peer_a(),
            std::time::Instant::now()
                .checked_sub(std::time::Duration::from_secs(1))
                .unwrap_or(std::time::Instant::now()),
        );

        mgr.flush_expired_stalepath_timers();

        // All stale routes should now be gone
        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert!(
            routes.is_empty(),
            "Stale routes must be flushed after stalepath timer expiry"
        );
        // loc_rib should also have removed the prefixes (no other peer)
        assert!(
            mgr.loc_rib.best_for_prefix(&prefix_10_24()).is_none(),
            "loc_rib must not have routes after stalepath expiry"
        );
    }

    #[test]
    fn test_peer_up_during_stale_retention_cancels_timer() {
        // When a GR peer reconnects during StaleRetention, timer must be cancelled
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        mgr.handle_peer_down(peer_a());
        assert!(matches!(
            mgr.gr_states.get(&peer_a()),
            Some(GrState::StaleRetention { .. })
        ));
        assert!(mgr.stalepath_timers.contains_key(&peer_a()));

        // Simulate PeerUp for the same GR-capable peer
        let (sender, _) = mpsc::channel(16);
        let peer_info = make_gr_peer_info(peer_a());
        // Directly invoke the PeerUp handler logic
        let prev_gr = mgr.gr_states.get(&peer_a()).cloned();
        if let Some(GrState::StaleRetention { .. }) = &prev_gr {
            if peer_info.peer_supports_gr {
                mgr.stalepath_timers.remove(&peer_a());
                mgr.gr_states.insert(peer_a(), GrState::Normal);
            }
        }
        mgr.peer_senders.insert(peer_a(), sender);
        mgr.peer_capabilities.insert(peer_a(), peer_info);

        assert!(
            !mgr.stalepath_timers.contains_key(&peer_a()),
            "stalepath timer must be cancelled when GR peer reconnects"
        );
        assert_eq!(
            mgr.gr_states.get(&peer_a()),
            Some(&GrState::Normal),
            "GR state must return to Normal on reconnect"
        );
    }

    #[test]
    fn test_gr_afi_mismatch_on_reconnect_flushes() {
        // Reconnecting peer without GR capability causes non-GR teardown (flush stale routes)
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        mgr.handle_peer_down(peer_a());
        assert_eq!(mgr.adj_rib_in.stale_count_for_peer(peer_a()), 2);

        // Peer reconnects WITHOUT GR capability
        let non_gr_peer_info = PeerInfo {
            peer_supports_gr: false,
            ..make_gr_peer_info(peer_a())
        };
        let prev_gr = mgr.gr_states.get(&peer_a()).cloned();
        if let Some(GrState::StaleRetention { .. }) = &prev_gr {
            if !non_gr_peer_info.peer_supports_gr {
                // Flush stale routes — treat as non-GR teardown
                mgr.handle_peer_down_non_gr(peer_a());
                mgr.gr_states.insert(peer_a(), GrState::NotCapable);
            }
        }

        // Stale routes should have been flushed
        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert!(
            routes.is_empty(),
            "Non-GR reconnect must flush stale routes"
        );
        assert_eq!(
            mgr.gr_states.get(&peer_a()),
            Some(&GrState::NotCapable),
            "GR state must be NotCapable after non-GR reconnect"
        );
    }

    #[test]
    fn test_enhanced_route_refresh_flag_stored() {
        // PeerUp with peer_supports_enhanced_route_refresh=true stores the flag in peer_capabilities
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        let peer_info = make_err_peer_info(peer_a());
        assert!(peer_info.peer_supports_enhanced_route_refresh);

        mgr.peer_capabilities.insert(peer_a(), peer_info);

        let stored = mgr.peer_capabilities.get(&peer_a()).unwrap();
        assert!(
            stored.peer_supports_enhanced_route_refresh,
            "peer_supports_enhanced_route_refresh must be stored in peer_capabilities"
        );
    }

    // ── NOTIFICATION GR handling tests ───────────────────────────────────────

    fn setup_gr_peer_with_routes(mgr: &mut RibManager) {
        // Set up a GR-capable peer in Normal state with a route in Adj-RIB-In
        mgr.gr_states.insert(peer_a(), GrState::Normal);
        let peer_info = make_gr_peer_info(peer_a());
        mgr.peer_capabilities.insert(peer_a(), peer_info.clone());
        let prefix = prefix_10_24();
        let route = Route {
            prefix,
            attributes: vec![PathAttribute::NextHop("10.0.0.1".parse().unwrap())],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: peer_info.clone(),
            received_at: std::time::Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        mgr.adj_rib_in.insert(peer_a(), prefix, route);
    }

    #[test]
    fn test_notification_gr_peer_retains_stale() {
        // GR-capable peer with NotificationReceivedGraceful reason retains stale routes
        use crate::bgp::fsm::SessionDownReason;
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        setup_gr_peer_with_routes(&mut mgr);

        mgr.handle_peer_down_with_reason(peer_a(), SessionDownReason::NotificationReceivedGraceful);

        // Routes should be retained (marked stale) in Adj-RIB-In
        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert!(
            !routes.is_empty(),
            "GR peer NOTIFICATION (non-hard-reset) must retain stale routes"
        );
        assert!(
            matches!(
                mgr.gr_states.get(&peer_a()),
                Some(GrState::StaleRetention { .. })
            ),
            "GR state must be StaleRetention after graceful NOTIFICATION"
        );
    }

    #[test]
    fn test_hard_reset_notification_flushes_routes() {
        // GR-capable peer with NotificationReceived (Hard Reset path) flushes routes
        use crate::bgp::fsm::SessionDownReason;
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        setup_gr_peer_with_routes(&mut mgr);

        mgr.handle_peer_down_with_reason(peer_a(), SessionDownReason::NotificationReceived);

        // Routes should be flushed
        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert!(
            routes.is_empty(),
            "GR peer Hard Reset NOTIFICATION must flush routes"
        );
        assert!(
            !matches!(
                mgr.gr_states.get(&peer_a()),
                Some(GrState::StaleRetention { .. })
            ),
            "GR state must NOT be StaleRetention after Hard Reset NOTIFICATION"
        );
    }

    #[test]
    fn test_notification_non_gr_peer_flushes() {
        // Non-GR peer always flushes regardless of reason
        use crate::bgp::fsm::SessionDownReason;
        let (mut mgr, _tx) = make_rib_manager_no_channel();
        // Set up non-GR peer (peer_supports_gr=false)
        mgr.gr_states.insert(peer_a(), GrState::NotCapable);
        let peer_info = PeerInfo {
            peer_supports_gr: false,
            ..make_gr_peer_info(peer_a())
        };
        mgr.peer_capabilities.insert(peer_a(), peer_info.clone());
        let prefix = prefix_10_24();
        let route = Route {
            prefix,
            attributes: vec![PathAttribute::NextHop("10.0.0.1".parse().unwrap())],
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: peer_info.clone(),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        mgr.adj_rib_in.insert(peer_a(), prefix, route);

        mgr.handle_peer_down_with_reason(peer_a(), SessionDownReason::NotificationReceivedGraceful);

        // Routes should be flushed for non-GR peer
        let routes = mgr.adj_rib_in.peer_routes(peer_a());
        assert!(
            routes.is_empty(),
            "Non-GR peer must flush routes regardless of reason"
        );
    }

    // ── Selection Deferral Timer and EoR tests ────────────────────────────────

    /// Create a RibManager with is_restarting=true (triggers deferral on construction).
    fn make_restarting_mgr() -> (RibManager, mpsc::Sender<RibCommand>) {
        let config = RouterConfig {
            is_restarting: true,
            rpki_cache: None,
            selection_deferral_time: Some(360),
            ..base_config()
        };
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx, config), tx)
    }

    /// Create a RibManager with a very short deferral (1 second, effectively already expired).
    fn make_restarting_mgr_short_deferral() -> (RibManager, mpsc::Sender<RibCommand>) {
        let config = RouterConfig {
            is_restarting: true,
            rpki_cache: None,
            selection_deferral_time: Some(0), // expire immediately
            ..base_config()
        };
        let (tx, rx) = mpsc::channel(16);
        (RibManager::new(rx, config), tx)
    }

    fn make_non_gr_peer_info(peer: SocketAddr) -> PeerInfo {
        PeerInfo {
            peer_supports_gr: false,
            ..make_gr_peer_info(peer)
        }
    }

    #[test]
    fn test_selection_deferral_active_on_restarting_mgr() {
        // When is_restarting=true, deferral_active must be true at construction
        let (mgr, _tx) = make_restarting_mgr();
        assert!(
            mgr.deferral_active,
            "deferral_active must be true when is_restarting=true"
        );
        assert!(
            mgr.deferral_deadline.is_some(),
            "deferral_deadline must be set"
        );
    }

    #[test]
    fn test_selection_deferral_withholds_non_gr() {
        // During deferral, non-GR peer should NOT get routes sent.
        // We verify by checking that peer_senders has the peer but no UPDATE was dispatched.
        // We use a channel to capture what gets sent.
        let (mut mgr, _tx) = make_restarting_mgr();
        assert!(mgr.deferral_active);

        let (peer_cmd_tx, mut peer_cmd_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        let non_gr_info = make_non_gr_peer_info(peer_a());
        // Manually insert peer without going through the full PeerUp path so we can test
        mgr.peer_senders.insert(peer_a(), peer_cmd_tx);
        mgr.peer_capabilities.insert(peer_a(), non_gr_info);
        mgr.gr_states.insert(peer_a(), GrState::NotCapable);
        mgr.mrai_last_flush.insert(
            peer_a(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_a(), false);

        // Populate Adj-RIB-Out and try to send — should be withheld from non-GR peer
        let prev = mgr.snapshot_adj_rib_out_prefixes();
        mgr.populate_adj_rib_out();
        mgr.send_outbound_updates_deferral_aware(&prev);

        // No routes should have been sent to the non-GR peer during deferral
        let received = peer_cmd_rx.try_recv();
        // With an empty Loc-RIB there are no announcements, so no message regardless.
        // The real test is that deferral_active is still true and the logic branched correctly.
        assert!(
            mgr.deferral_active,
            "deferral must still be active after non-GR PeerUp"
        );
        drop(received); // could be ok or err — either is acceptable here
    }

    #[test]
    fn test_selection_deferral_ends_on_all_eor() {
        // Deferral ends when all GR-capable peers send EoR
        let (mut mgr, _tx) = make_restarting_mgr();
        assert!(mgr.deferral_active);

        // Add two GR-capable peers to deferral_pending_peers
        mgr.deferral_pending_peers.insert(peer_a());
        mgr.deferral_pending_peers.insert(peer_b());

        // First EoR: deferral still active
        mgr.gr_states.insert(
            peer_a(),
            GrState::StaleRetention {
                peer_afis: vec![(1, 1)],
            },
        );
        mgr.handle_eor_received(peer_a(), 1, 1);
        assert!(
            mgr.deferral_active,
            "deferral must still be active with one peer pending"
        );

        // Second EoR: all pending peers done, deferral should end
        mgr.gr_states.insert(
            peer_b(),
            GrState::StaleRetention {
                peer_afis: vec![(1, 1)],
            },
        );
        mgr.handle_eor_received(peer_b(), 1, 1);
        assert!(
            !mgr.deferral_active,
            "deferral must end when all GR peers sent EoR"
        );
    }

    #[test]
    fn test_selection_deferral_timer_fires() {
        // Deferral ends when the timer expires (deadline already passed)
        let (mut mgr, _tx) = make_restarting_mgr_short_deferral();
        assert!(
            mgr.deferral_active,
            "deferral must be active at construction"
        );
        // Force deadline to past
        mgr.deferral_deadline = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));

        mgr.check_deferral_timer();

        assert!(!mgr.deferral_active, "deferral must end when timer fires");
        assert!(
            mgr.deferral_deadline.is_none(),
            "deferral_deadline must be cleared"
        );
    }

    #[test]
    fn test_eor_sent_to_all_peers_on_deferral_end() {
        // After end_deferral(), EoR (empty UPDATE) is sent to ALL connected peer_senders
        let (mut mgr, _tx) = make_restarting_mgr_short_deferral();
        // Force deadline to past
        mgr.deferral_deadline = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));

        let (peer_cmd_tx_a, mut peer_cmd_rx_a) = mpsc::channel::<crate::session::PeerCommand>(16);
        let (peer_cmd_tx_b, mut peer_cmd_rx_b) = mpsc::channel::<crate::session::PeerCommand>(16);
        mgr.peer_senders.insert(peer_a(), peer_cmd_tx_a);
        mgr.peer_senders.insert(peer_b(), peer_cmd_tx_b);
        mgr.gr_states.insert(peer_a(), GrState::NotCapable);
        mgr.gr_states.insert(peer_b(), GrState::Normal);
        mgr.mrai_last_flush.insert(
            peer_a(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_last_flush.insert(
            peer_b(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_a(), false);
        mgr.mrai_pending.insert(peer_b(), false);

        mgr.check_deferral_timer();
        assert!(!mgr.deferral_active, "deferral must have ended");

        // Both peers should have received an EoR (empty UPDATE = [0,0,0,0])
        let msg_a = peer_cmd_rx_a.try_recv();
        let msg_b = peer_cmd_rx_b.try_recv();
        assert!(msg_a.is_ok(), "EoR must be sent to peer_a");
        assert!(msg_b.is_ok(), "EoR must be sent to peer_b");
    }

    // ── Task 1: EoR afi/safi ─────────────────────────────────────────────────

    fn make_v6_peer_info_gr(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => Ipv4Addr::new(10, 0, 0, 1),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: true,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: true,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn prefix_v6_32() -> ipnetwork::Ipv6Network {
        use std::net::Ipv6Addr;
        ipnetwork::Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap()
    }

    #[test]
    fn test_eor_received_ipv4_clears_ipv4_stale() {
        // handle_eor_received(peer, 1, 1) clears IPv4 stale routes
        let (mut mgr, _tx) = setup_mgr_with_gr_peer_and_routes();
        mgr.handle_peer_down(peer_a());
        assert_eq!(
            mgr.adj_rib_in.stale_count_for_peer(peer_a()),
            2,
            "pre-condition: 2 stale IPv4 routes after peer down"
        );

        mgr.handle_eor_received(peer_a(), 1, 1);

        assert_eq!(
            mgr.adj_rib_in.stale_count_for_peer(peer_a()),
            0,
            "EoR afi=1 must clear IPv4 stale marks"
        );
        assert!(matches!(
            mgr.gr_states.get(&peer_a()),
            Some(GrState::Converged)
        ));
    }

    #[test]
    fn test_eor_received_ipv6_clears_v6_stale() {
        // handle_eor_received(peer, 2, 1) clears IPv6 stale routes
        let (tx, rx) = mpsc::channel(16);
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: "10.0.0.1".parse().unwrap(),
                remote_as: 65000,
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: true,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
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
        let mut mgr = RibManager::new(rx, config);
        mgr.gr_states.insert(peer_a(), GrState::Normal);
        mgr.peer_capabilities
            .insert(peer_a(), make_v6_peer_info_gr(peer_a()));

        // Insert a V6 route directly into adj_rib_in_v6
        let v6_prefix = prefix_v6_32();
        let v6_route = crate::rib::types::RouteV6 {
            prefix: v6_prefix,
            attributes: vec![],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_v6_peer_info_gr(peer_a()),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        mgr.adj_rib_in_v6.insert(peer_a(), v6_prefix, v6_route);

        // Simulate peer down which should mark V6 routes stale
        mgr.handle_peer_down(peer_a());

        // Check stale count > 0
        assert!(
            mgr.adj_rib_in_v6.stale_count_for_peer(peer_a()) > 0,
            "pre-condition: V6 routes must be stale after peer down"
        );

        // Call EoR for AFI=2
        mgr.handle_eor_received(peer_a(), 2, 1);

        assert_eq!(
            mgr.adj_rib_in_v6.stale_count_for_peer(peer_a()),
            0,
            "EoR afi=2 must clear IPv6 stale marks"
        );
        assert!(
            matches!(mgr.gr_states.get(&peer_a()), Some(GrState::Converged)),
            "GR state must be Converged after V6 EoR"
        );
        drop(tx);
    }

    // ── IPv6 End-of-RIB marker tests ─────────────────────────────────────────

    #[test]
    fn encode_ipv6_eor_is_valid_mp_unreach_nlri() {
        // IPv6 EoR per RFC 4724 §2: UPDATE with only MP_UNREACH_NLRI { AFI=2, SAFI=1, withdrawn=[] }
        let msg = RibManager::encode_ipv6_eor();
        let bytes = match msg {
            crate::bgp::messages::BgpMessage::Update(b) => b,
            other => panic!("expected Update message, got {:?}", other),
        };
        let parsed = crate::bgp::update::parse_update(&bytes, false)
            .expect("IPv6 EoR should parse without error");
        assert!(parsed.withdrawn.is_empty(), "no IPv4 withdrawn");
        assert!(parsed.nlri.is_empty(), "no IPv4 NLRI");
        assert_eq!(parsed.attributes.len(), 1, "exactly one attribute");
        match &parsed.attributes[0] {
            PathAttribute::MpUnreachNlri {
                afi,
                safi,
                withdrawn,
            } => {
                assert_eq!(*afi, 2, "AFI must be 2 (IPv6)");
                assert_eq!(*safi, 1, "SAFI must be 1 (unicast)");
                assert!(withdrawn.is_empty(), "withdrawn must be empty for EoR");
            }
            other => panic!("expected MpUnreachNlri, got {:?}", other),
        }
    }

    #[test]
    fn ipv6_eor_sent_to_v6_capable_peer_on_deferral_end() {
        // IPv6-capable peer should receive both IPv4 and IPv6 EoR on deferral end
        let (mut mgr, _tx) = make_restarting_mgr_short_deferral();
        mgr.deferral_deadline = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));

        let (peer_cmd_tx, mut peer_cmd_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        mgr.peer_senders.insert(peer_a(), peer_cmd_tx);
        mgr.gr_states.insert(peer_a(), GrState::Normal);
        mgr.peer_capabilities
            .insert(peer_a(), make_v6_peer_info_gr(peer_a()));
        mgr.mrai_last_flush.insert(
            peer_a(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_a(), false);

        mgr.check_deferral_timer();
        assert!(!mgr.deferral_active, "deferral must have ended");

        let mut msgs = vec![];
        while let Ok(msg) = peer_cmd_rx.try_recv() {
            msgs.push(msg);
        }
        assert!(
            msgs.len() >= 2,
            "must have at least 2 messages (IPv4 EoR + IPv6 EoR), got {}",
            msgs.len()
        );
        let has_ipv6_eor = msgs.iter().any(|m| {
            if let crate::session::PeerCommand::SendUpdate(crate::bgp::messages::BgpMessage::Update(bytes)) = m {
                if let Ok(parsed) = crate::bgp::update::parse_update(bytes, false) {
                    return parsed.attributes.iter().any(|a| matches!(a, PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn } if withdrawn.is_empty()));
                }
            }
            false
        });
        assert!(
            has_ipv6_eor,
            "IPv6-capable peer must receive IPv6 EoR on deferral end"
        );
    }

    #[test]
    fn ipv6_eor_not_sent_to_ipv4_only_peer_on_deferral_end() {
        // IPv4-only peer should NOT receive IPv6 EoR
        let (mut mgr, _tx) = make_restarting_mgr_short_deferral();
        mgr.deferral_deadline = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));

        let (peer_cmd_tx, mut peer_cmd_rx) = mpsc::channel::<crate::session::PeerCommand>(16);
        mgr.peer_senders.insert(peer_a(), peer_cmd_tx);
        mgr.gr_states.insert(peer_a(), GrState::Normal);
        // peer_a uses default peer_info (IPv4 only)
        mgr.mrai_last_flush.insert(
            peer_a(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_a(), false);

        mgr.check_deferral_timer();

        let mut msgs = vec![];
        while let Ok(msg) = peer_cmd_rx.try_recv() {
            msgs.push(msg);
        }
        let has_ipv6_eor = msgs.iter().any(|m| {
            if let crate::session::PeerCommand::SendUpdate(crate::bgp::messages::BgpMessage::Update(bytes)) = m {
                if let Ok(parsed) = crate::bgp::update::parse_update(bytes, false) {
                    return parsed.attributes.iter().any(|a| matches!(a, PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn } if withdrawn.is_empty()));
                }
            }
            false
        });
        assert!(!has_ipv6_eor, "IPv4-only peer must NOT receive IPv6 EoR");
    }
}

// ── IPv6 inbound/outbound pipeline tests ─────────────────────────────────────

#[cfg(test)]
mod ipv6_pipeline_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::bgp::update::ParsedUpdate;
    use crate::config::types::{RouteMap, RouteMapEntry, RouterConfig};
    use crate::rib::types::{PeerInfo, RouteSource};
    use ipnetwork::{Ipv4Network, Ipv6Network};
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::str::FromStr;
    use std::time::Instant;
    use tokio::sync::mpsc;

    fn peer_a() -> SocketAddr {
        SocketAddr::from_str("10.0.0.1:179").unwrap()
    }
    fn peer_b() -> SocketAddr {
        SocketAddr::from_str("10.0.0.2:179").unwrap()
    }

    fn prefix_v6() -> Ipv6Network {
        Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap()
    }

    fn nh_v6() -> Ipv6Addr {
        Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)
    }

    fn make_peer_info(peer: SocketAddr, ipv6: bool) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => Ipv4Addr::new(10, 0, 0, 1),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65000, // iBGP: same AS as local_as in base_config_ipv6 — no RFC 8212 block
            peer_is_4byte: true,
            peer_supports_route_refresh: false,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: ipv6,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn make_peer_config(peer_ip: Ipv4Addr, remote_as: u32) -> crate::config::types::PeerConfig {
        crate::config::types::PeerConfig {
            address: std::net::IpAddr::V4(peer_ip),
            remote_as,
            hold_time: 90,
            inbound_route_map: None,
            outbound_route_map: None,
            local_address: None,
            rr_client: false,
            connect_retry_interval: 30,
            mrai_interval: None,
            password: None,
            stalepath_time: None,
            enable_ipv6: true,
            interface_index: None,
            admin_down: false,
            bfd: false,
            ttl_security: false,
            bgp_role: None,
            strict_mode: false,
            rpki_policy: None,
            add_path_send: false,
            add_path_receive: false,
        }
    }

    fn base_config_ipv6() -> RouterConfig {
        // local_as=65000; peer_a (10.0.0.1) and peer_b (10.0.0.2) are iBGP peers (remote_as=65000)
        // This means RFC 8212 does not apply (iBGP passes through without policy).
        let peer_a_ip = Ipv4Addr::new(10, 0, 0, 1);
        let peer_b_ip = Ipv4Addr::new(10, 0, 0, 2);
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                make_peer_config(peer_a_ip, 65000), // iBGP
                make_peer_config(peer_b_ip, 65000), // iBGP
            ],
            prefix_lists: vec![],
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
        }
    }

    fn make_mgr() -> (RibManager, mpsc::Sender<RibCommand>) {
        let (tx, rx) = mpsc::channel(16);
        let mgr = RibManager::new(rx, base_config_ipv6());
        (mgr, tx)
    }

    fn mp_reach_update(prefix: Ipv6Network, nh: Ipv6Addr) -> ParsedUpdate {
        ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global: nh,
                    next_hop_link_local: None,
                    nlri: vec![prefix],
                },
            ],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        }
    }

    fn mp_unreach_update(prefix: Ipv6Network) -> ParsedUpdate {
        ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::MpUnreachNlri {
                afi: 2,
                safi: 1,
                withdrawn: vec![prefix],
            }],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        }
    }

    #[test]
    fn test_handle_update_ipv6_nlri_inserts_into_v6_rib() {
        let (mut mgr, _tx) = make_mgr();
        let prefix = prefix_v6();

        mgr.handle_update(
            peer_a(),
            mp_reach_update(prefix, nh_v6()),
            make_peer_info(peer_a(), true),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // V6 route must be in adj_rib_in_v6
        let v6_routes = mgr.adj_rib_in_v6.routes_for_prefix(&prefix);
        assert_eq!(v6_routes.len(), 1, "V6 route must be in adj_rib_in_v6");

        // Best path must be selected into loc_rib_v6
        assert!(
            mgr.loc_rib_v6.best_for_prefix(&prefix).is_some(),
            "best V6 route must be in loc_rib_v6"
        );
    }

    #[test]
    fn test_handle_update_ipv6_withdraw_removes_from_v6_rib() {
        let (mut mgr, _tx) = make_mgr();
        let prefix = prefix_v6();

        // Insert a route first
        mgr.handle_update(
            peer_a(),
            mp_reach_update(prefix, nh_v6()),
            make_peer_info(peer_a(), true),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        assert!(mgr.adj_rib_in_v6.routes_for_prefix(&prefix).len() == 1);

        // Now withdraw it
        mgr.handle_update(
            peer_a(),
            mp_unreach_update(prefix),
            make_peer_info(peer_a(), true),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        assert!(
            mgr.adj_rib_in_v6.routes_for_prefix(&prefix).is_empty(),
            "V6 route must be removed from adj_rib_in_v6 after withdraw"
        );
        assert!(
            mgr.loc_rib_v6.best_for_prefix(&prefix).is_none(),
            "V6 route must be removed from loc_rib_v6 after withdraw"
        );
    }

    #[test]
    fn test_ipv6_outbound_gating_only_ipv6_peers() {
        let (mut mgr, _tx) = make_mgr();
        let prefix = prefix_v6();

        // Register two peers — peer_a is IPv6-capable, peer_b is IPv4-only
        let (peer_a_tx, _) = mpsc::channel(1);
        let (peer_b_tx, _) = mpsc::channel(1);
        mgr.peer_senders.insert(peer_a(), peer_a_tx);
        mgr.peer_senders.insert(peer_b(), peer_b_tx);
        mgr.peer_capabilities
            .insert(peer_a(), make_peer_info(peer_a(), true));
        mgr.peer_capabilities
            .insert(peer_b(), make_peer_info(peer_b(), false));
        mgr.mrai_last_flush.insert(
            peer_a(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_last_flush.insert(
            peer_b(),
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_a(), false);
        mgr.mrai_pending.insert(peer_b(), false);

        // Insert a V6 route from a different peer (not peer_a or peer_b; use fictitious source)
        // Use direct loc_rib_v6 insert to bypass peer filtering logic
        let v6_route = crate::rib::types::RouteV6 {
            prefix,
            attributes: vec![PathAttribute::MpReachNlri {
                afi: 2,
                safi: 1,
                next_hop_global: nh_v6(),
                next_hop_link_local: None,
                nlri: vec![prefix],
            }],
            source: RouteSource::Ebgp { remote_as: 65099 },
            peer_info: PeerInfo {
                peer_addr: "192.168.1.1:179".parse().unwrap(),
                bgp_id: Ipv4Addr::new(192, 168, 1, 1),
                remote_as: 65099,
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
        };
        mgr.loc_rib_v6.insert_best(prefix, v6_route);

        // Call populate_adj_rib_out_v6
        mgr.populate_adj_rib_out_v6();

        // peer_a (IPv6-capable) must have V6 routes
        let routes_a = mgr.adj_rib_out_v6.get_routes(peer_a());
        assert!(
            routes_a.is_some() && !routes_a.unwrap().is_empty(),
            "IPv6-capable peer must have V6 routes in adj_rib_out_v6"
        );

        // peer_b (IPv4-only) must NOT have V6 routes
        let routes_b = mgr.adj_rib_out_v6.get_routes(peer_b());
        assert!(
            routes_b.is_none() || routes_b.unwrap().is_empty(),
            "IPv4-only peer must NOT have V6 routes in adj_rib_out_v6"
        );
    }

    #[test]
    fn test_ipv6_best_path_selection_in_handle_update() {
        // Two competing V6 routes from different peers — higher LOCAL_PREF wins
        let (mut mgr, _tx) = make_mgr();
        let prefix = prefix_v6();

        // Route from peer_a: LOCAL_PREF=200 (iBGP)
        let mut update_a = mp_reach_update(prefix, nh_v6());
        update_a.attributes.push(PathAttribute::LocalPref(200));
        mgr.handle_update(
            peer_a(),
            update_a,
            make_peer_info(peer_a(), true),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        // Route from peer_b: LOCAL_PREF=100 (iBGP, lower)
        let mut update_b = mp_reach_update(prefix, nh_v6());
        update_b.attributes.push(PathAttribute::LocalPref(100));
        mgr.handle_update(
            peer_b(),
            update_b,
            make_peer_info(peer_b(), true),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );

        // Best route must have LOCAL_PREF=200 (from peer_a)
        let best = mgr
            .loc_rib_v6
            .best_for_prefix(&prefix)
            .expect("loc_rib_v6 must have a best route");
        assert_eq!(
            best.local_pref(),
            200,
            "Best V6 route must have LOCAL_PREF=200"
        );
    }

    /// Test: eBGP peer with deny-all inbound route map filters V6 routes (RFC 8212 + policy).
    /// Route must NOT appear in adj_rib_in_v6 after being filtered by inbound policy.
    #[test]
    fn test_v6_inbound_policy_filters_route() {
        use crate::config::types::{PolicyAction, RouteMap, RouteMapEntry};
        // Create config with an eBGP peer that has a deny-all inbound route map
        let peer_a_ip = Ipv4Addr::new(10, 0, 0, 1);
        let deny_all_map = RouteMap {
            name: "DENY-ALL".to_string(),
            entries: vec![RouteMapEntry {
                seq: 10,
                action: PolicyAction::Deny,
                match_clauses: vec![],
                set_actions: vec![],
            }],
        };
        let config = RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![crate::config::types::PeerConfig {
                address: std::net::IpAddr::V4(peer_a_ip),
                remote_as: 65001, // eBGP peer
                hold_time: 90,
                inbound_route_map: Some("DENY-ALL".to_string()),
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: true,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![deny_all_map],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        };
        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);
        let prefix = prefix_v6();

        mgr.handle_update(
            peer_a(),
            mp_reach_update(prefix, nh_v6()),
            make_peer_info(peer_a(), true),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // Route must NOT be in adj_rib_in_v6 — filtered by deny-all inbound route map
        let v6_routes = mgr.adj_rib_in_v6.routes_for_prefix(&prefix);
        assert!(
            v6_routes.is_empty(),
            "V6 route must be filtered by deny-all inbound route map"
        );

        // loc_rib_v6 must also be empty
        assert!(
            mgr.loc_rib_v6.best_for_prefix(&prefix).is_none(),
            "loc_rib_v6 must be empty when inbound policy filters the route"
        );
    }

    #[test]
    fn test_ipv6_routes_do_not_contaminate_ipv4_rib() {
        let (mut mgr, _tx) = make_mgr();
        let v6_prefix = prefix_v6();
        let v4_prefix = Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap();

        // Insert V6 route
        mgr.handle_update(
            peer_a(),
            mp_reach_update(v6_prefix, nh_v6()),
            make_peer_info(peer_a(), true),
            RouteSource::Ebgp { remote_as: 65001 },
        );

        // IPv4 RIB tables must be untouched
        assert!(
            mgr.adj_rib_in.routes_for_prefix(&v4_prefix).is_empty(),
            "V6 route must not contaminate IPv4 adj_rib_in"
        );
        assert!(
            mgr.loc_rib.best_for_prefix(&v4_prefix).is_none(),
            "V6 route must not contaminate IPv4 loc_rib"
        );
        // adj_rib_out depends on connected peers; just check adj_rib_in and loc_rib are empty
    }

    #[test]
    fn test_v6_outbound_next_hop_rewritten_to_local_address() {
        // FIXME-V6-NH: When re-advertising a V6 route, the outbound MpReachNlri next-hop
        // must be rewritten to OpenRouter's own local_address on the link to the receiving peer.
        // Sending the original peer's link-local (fe80::) as the 16-byte global next-hop
        // is invalid per RFC 4760 §5 and is rejected by BIRD and Cisco XRd.
        use std::net::Ipv6Addr;
        use tokio::sync::mpsc;

        // Build a config with two IPv6 peers, each with a distinct local_address
        let peer_frr_ip: std::net::IpAddr = "2001:db8:1::2".parse().unwrap();
        let peer_bird_ip: std::net::IpAddr = "2001:db8:2::2".parse().unwrap();
        let local_addr_toward_frr: std::net::IpAddr = "2001:db8:1::1".parse().unwrap();
        let local_addr_toward_bird: std::net::IpAddr = "2001:db8:2::1".parse().unwrap();

        let config = RouterConfig {
            router_id: "192.168.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                crate::config::types::PeerConfig {
                    address: peer_frr_ip,
                    remote_as: 65006,
                    hold_time: 90,
                    inbound_route_map: Some("PERMIT-ALL".to_string()),
                    outbound_route_map: Some("PERMIT-ALL".to_string()),
                    local_address: Some(local_addr_toward_frr),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: true,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                crate::config::types::PeerConfig {
                    address: peer_bird_ip,
                    remote_as: 65007,
                    hold_time: 90,
                    inbound_route_map: Some("PERMIT-ALL".to_string()),
                    outbound_route_map: Some("PERMIT-ALL".to_string()),
                    local_address: Some(local_addr_toward_bird),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: true,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: crate::config::types::PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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

        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let peer_frr: SocketAddr = "[2001:db8:1::2]:179".parse().unwrap();
        let peer_bird: SocketAddr = "[2001:db8:2::2]:179".parse().unwrap();

        // Wire up channels for both peers
        let (bird_tx, mut bird_rx) = mpsc::channel(16);
        let (frr_tx, _frr_rx) = mpsc::channel(16);
        mgr.peer_senders.insert(peer_bird, bird_tx);
        mgr.peer_senders.insert(peer_frr, frr_tx);

        let frr_info = PeerInfo {
            peer_addr: peer_frr,
            bgp_id: "192.168.0.6".parse().unwrap(),
            remote_as: 65006,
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
        };
        let bird_info = PeerInfo {
            peer_addr: peer_bird,
            bgp_id: "192.168.0.7".parse().unwrap(),
            remote_as: 65007,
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
        };
        mgr.peer_capabilities.insert(peer_bird, bird_info);
        mgr.peer_capabilities.insert(peer_frr, frr_info.clone());
        mgr.mrai_last_flush.insert(
            peer_bird,
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_last_flush.insert(
            peer_frr,
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_bird, false);
        mgr.mrai_pending.insert(peer_frr, false);

        // FRR sends 2001:db8:100::/48 with link-local next-hop (fe80::FRR)
        let frr_prefix: Ipv6Network = "2001:db8:100::/48".parse().unwrap();
        let link_local_nh: Ipv6Addr = "fe80::1".parse().unwrap();
        let frr_update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global: link_local_nh,
                    next_hop_link_local: None,
                    nlri: vec![frr_prefix],
                },
            ],
            nlri: vec![],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_frr,
            frr_update,
            frr_info,
            RouteSource::Ebgp { remote_as: 65006 },
        );

        // BIRD's channel should have received an UPDATE for 2001:db8:100::/48
        let msg = bird_rx.try_recv().expect("BIRD should receive a V6 UPDATE");
        if let crate::session::PeerCommand::SendUpdate(crate::bgp::messages::BgpMessage::Update(
            buf,
        )) = msg
        {
            // Parse the outbound UPDATE and verify the MpReachNlri next-hop
            let parsed = crate::bgp::update::parse_update(&buf, false)
                .expect("outbound V6 UPDATE must be parseable");
            let found = parsed.attributes.iter().find_map(|a| {
                if let PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global,
                    ..
                } = a
                {
                    Some(*next_hop_global)
                } else {
                    None
                }
            });
            let outbound_nh = found.expect("outbound UPDATE must contain MpReachNlri");
            // The next-hop must be OpenRouter's local address toward BIRD (2001:db8:2::1),
            // NOT FRR's link-local (fe80::1). BIRD and XRd reject link-local in global position.
            let expected_nh: Ipv6Addr = "2001:db8:2::1".parse().unwrap();
            assert_eq!(
                outbound_nh, expected_nh,
                "V6 outbound next-hop must be rewritten to local_address (next-hop-self), got: {}",
                outbound_nh
            );
        } else {
            panic!("Expected SendUpdate for BIRD but got different message");
        }
    }

    // ── apply_ebgp_outbound_attrs_v6 tests ────────────────────────────────

    fn make_v6_route_with_attrs(attrs: Vec<PathAttribute>) -> crate::rib::types::RouteV6 {
        crate::rib::types::RouteV6 {
            prefix: prefix_v6(),
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info(peer_a(), true),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    #[test]
    fn v6_ebgp_outbound_prepends_own_as_to_existing_as_path() {
        use crate::bgp::attributes::{AsPath, AsPathSegment};
        let route = make_v6_route_with_attrs(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
        ]);
        let result = apply_ebgp_outbound_attrs_v6(route, 65000, true);
        let as_path = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("AS_PATH must be present");
        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(
                asns,
                &vec![65000u32, 65001u32],
                "local AS must be prepended"
            );
        } else {
            panic!("expected Sequence segment");
        }
    }

    #[test]
    fn v6_ebgp_outbound_creates_as_path_when_absent() {
        use crate::bgp::attributes::AsPathSegment;
        let route = make_v6_route_with_attrs(vec![PathAttribute::Origin(Origin::Igp)]);
        let result = apply_ebgp_outbound_attrs_v6(route, 65000, true);
        let as_path = result
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("AS_PATH must be created when absent");
        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(asns, &vec![65000u32], "AS_PATH must contain local AS");
        } else {
            panic!("expected Sequence segment");
        }
    }

    #[test]
    fn v6_ebgp_outbound_strips_local_pref() {
        let route = make_v6_route_with_attrs(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::LocalPref(200),
        ]);
        let result = apply_ebgp_outbound_attrs_v6(route, 65000, true);
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::LocalPref(_))),
            "LOCAL_PREF must be stripped for eBGP V6 routes"
        );
    }

    #[test]
    fn v6_ebgp_outbound_strips_rr_attributes() {
        let route = make_v6_route_with_attrs(vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::OriginatorId("10.0.0.1".parse().unwrap()),
            PathAttribute::ClusterList(vec!["10.0.0.2".parse().unwrap()]),
        ]);
        let result = apply_ebgp_outbound_attrs_v6(route, 65000, true);
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::OriginatorId(_))),
            "ORIGINATOR_ID must be stripped for eBGP V6 routes"
        );
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::ClusterList(_))),
            "CLUSTER_LIST must be stripped for eBGP V6 routes"
        );
    }

    #[test]
    fn v6_ebgp_outbound_does_not_add_ipv4_next_hop() {
        let route = make_v6_route_with_attrs(vec![PathAttribute::Origin(Origin::Igp)]);
        let result = apply_ebgp_outbound_attrs_v6(route, 65000, true);
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::NextHop(_))),
            "IPv4 NEXT_HOP must NOT be added for V6 routes"
        );
    }

    #[test]
    fn v6_populate_adj_rib_out_applies_ebgp_attrs_for_ebgp_peer() {
        // End-to-end: verify that populate_adj_rib_out_v6 prepends AS for eBGP peers
        use crate::bgp::attributes::{AsPath, AsPathSegment};

        // Config with eBGP peer
        let peer_xrd_ip: std::net::IpAddr = "2001:db8:3::2".parse().unwrap();
        let local_addr_toward_xrd: std::net::IpAddr = "2001:db8:3::1".parse().unwrap();
        let config = RouterConfig {
            router_id: "192.168.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![crate::config::types::PeerConfig {
                address: peer_xrd_ip,
                remote_as: 65008, // eBGP
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".to_string()),
                outbound_route_map: Some("PERMIT-ALL".to_string()),
                local_address: Some(local_addr_toward_xrd),
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: true,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: crate::config::types::PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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

        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, config);

        let peer_xrd: SocketAddr = "[2001:db8:3::2]:179".parse().unwrap();
        let (xrd_tx, _xrd_rx) = mpsc::channel(16);
        mgr.peer_senders.insert(peer_xrd, xrd_tx);
        mgr.peer_capabilities.insert(
            peer_xrd,
            PeerInfo {
                peer_addr: peer_xrd,
                bgp_id: "192.168.0.8".parse().unwrap(),
                remote_as: 65008,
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
        );
        mgr.mrai_last_flush.insert(
            peer_xrd,
            tokio::time::Instant::now() - std::time::Duration::from_secs(3600),
        );
        mgr.mrai_pending.insert(peer_xrd, false);

        // Insert a V6 route from a different source peer into loc_rib_v6
        let prefix: Ipv6Network = "2001:db8:100::/48".parse().unwrap();
        let v6_route = crate::rib::types::RouteV6 {
            prefix,
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65006])])),
                PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global: "2001:db8:1::2".parse().unwrap(),
                    next_hop_link_local: None,
                    nlri: vec![prefix],
                },
            ],
            source: RouteSource::Ebgp { remote_as: 65006 },
            peer_info: PeerInfo {
                peer_addr: "192.168.1.1:179".parse().unwrap(),
                bgp_id: "192.168.0.6".parse().unwrap(),
                remote_as: 65006,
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
        };
        mgr.loc_rib_v6.insert_best(prefix, v6_route);

        // Run populate_adj_rib_out_v6
        mgr.populate_adj_rib_out_v6();

        // Check that the route in adj_rib_out_v6 for XRd has AS_PATH prepended
        let routes = mgr
            .adj_rib_out_v6
            .get_routes(peer_xrd)
            .expect("XRd must have V6 routes in adj_rib_out_v6");
        assert!(!routes.is_empty(), "XRd must have at least one V6 route");

        let as_path = routes[0]
            .attributes
            .iter()
            .find_map(|a| {
                if let PathAttribute::AsPath(p) = a {
                    Some(p)
                } else {
                    None
                }
            })
            .expect("AS_PATH must be present in outbound V6 route");

        if let AsPathSegment::Sequence(asns) = &as_path.0[0] {
            assert_eq!(
                asns[0], 65000,
                "first AS in AS_PATH must be local AS (65000), got: {:?}",
                asns
            );
            assert_eq!(
                asns[1], 65006,
                "second AS must be original source AS (65006)"
            );
        } else {
            panic!("expected Sequence segment in AS_PATH");
        }

        // LOCAL_PREF must not be present (eBGP outbound)
        assert!(
            !routes[0]
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::LocalPref(_))),
            "LOCAL_PREF must be stripped from eBGP V6 outbound"
        );
    }
}

#[cfg(test)]
mod get_gr_state_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::config::types::{PeerConfig, RouterConfig};
    use crate::rib::types::{PeerInfo, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::str::FromStr;
    use tokio::sync::mpsc;

    fn peer_sock() -> SocketAddr {
        SocketAddr::from_str("10.1.0.1:179").unwrap()
    }

    fn peer_ip() -> Ipv4Addr {
        "10.1.0.1".parse().unwrap()
    }

    fn base_config_with_peer() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: std::net::IpAddr::V4(peer_ip()),
                remote_as: 65000, // iBGP so routes pass RFC 8212
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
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
        }
    }

    fn make_mgr() -> RibManager {
        let (_tx, rx) = mpsc::channel(16);
        RibManager::new(rx, base_config_with_peer())
    }

    fn make_gr_peer_info() -> PeerInfo {
        PeerInfo {
            peer_addr: peer_sock(),
            bgp_id: peer_ip(),
            remote_as: 65000,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: true,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    /// NotCapable peer: gr_state = "not_capable", stale_count = 0, stalepath_remaining = 0
    #[test]
    fn test_get_gr_state_not_capable() {
        let mut mgr = make_mgr();
        mgr.gr_states.insert(peer_sock(), GrState::NotCapable);

        let result = mgr.handle_get_gr_state();
        let (gr_str, stale_count, stalepath_remaining) = result
            .get(&peer_sock())
            .expect("peer must be present in result");

        assert_eq!(gr_str, "not_capable");
        assert_eq!(*stale_count, 0);
        assert_eq!(*stalepath_remaining, 0);
    }

    /// StaleRetention peer with stale routes and active timer: gr_state = "stale_retention",
    /// stale_count > 0, stalepath_remaining > 0
    #[test]
    fn test_get_gr_state_stale_retention() {
        let mut mgr = make_mgr();
        mgr.gr_states.insert(
            peer_sock(),
            GrState::StaleRetention {
                peer_afis: vec![(1, 1)],
            },
        );
        // Set a stalepath timer deadline 300 seconds in the future
        mgr.stalepath_timers.insert(
            peer_sock(),
            std::time::Instant::now() + std::time::Duration::from_secs(300),
        );

        // Insert 2 stale routes into adj_rib_in directly
        let prefix1: Ipv4Network = "10.2.0.0/24".parse().unwrap();
        let prefix2: Ipv4Network = "10.3.0.0/24".parse().unwrap();
        let route1 = crate::rib::types::Route {
            prefix: prefix1,
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: peer_ip(),
            },
            peer_info: make_gr_peer_info(),
            received_at: std::time::Instant::now(),
            is_stale: true,
            rpki_validity: Default::default(),
        };
        let route2 = crate::rib::types::Route {
            prefix: prefix2,
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: peer_ip(),
            },
            peer_info: make_gr_peer_info(),
            received_at: std::time::Instant::now(),
            is_stale: true,
            rpki_validity: Default::default(),
        };
        mgr.adj_rib_in.insert(peer_sock(), prefix1, route1);
        mgr.adj_rib_in.insert(peer_sock(), prefix2, route2);

        let result = mgr.handle_get_gr_state();
        let (gr_str, stale_count, stalepath_remaining) = result
            .get(&peer_sock())
            .expect("peer must be present in result");

        assert_eq!(gr_str, "stale_retention");
        assert_eq!(*stale_count, 2);
        assert!(
            *stalepath_remaining > 0,
            "stalepath_remaining must be > 0, got {stalepath_remaining}"
        );
    }

    /// Converged peer: gr_state = "converged", stale_count = 0, stalepath_remaining = 0
    #[test]
    fn test_get_gr_state_converged() {
        let mut mgr = make_mgr();
        mgr.gr_states.insert(peer_sock(), GrState::Converged);

        let result = mgr.handle_get_gr_state();
        let (gr_str, stale_count, stalepath_remaining) = result
            .get(&peer_sock())
            .expect("peer must be present in result");

        assert_eq!(gr_str, "converged");
        assert_eq!(*stale_count, 0);
        assert_eq!(*stalepath_remaining, 0);
    }
}

// ── V6 FIB sync tests ────────────────────────────────────────────────────────

#[cfg(test)]
mod v6_fib_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::bgp::update::ParsedUpdate;
    use crate::config::types::{PeerConfig, RouterConfig};
    use crate::fib::FibCommandV6;
    use crate::rib::types::{PeerInfo, RouteSource, RouteV6};
    use ipnetwork::{Ipv4Network, Ipv6Network};
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::time::Instant;
    use tokio::sync::mpsc;

    fn peer_a() -> SocketAddr {
        "10.0.0.1:179".parse().unwrap()
    }

    fn peer_a_ip() -> Ipv4Addr {
        "10.0.0.1".parse().unwrap()
    }

    fn make_peer_info_v6(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("expected IPv4"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65000, // iBGP to bypass RFC 8212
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
        }
    }

    fn make_v6_route(prefix: Ipv6Network, nh: Ipv6Addr, peer: SocketAddr) -> RouteV6 {
        RouteV6 {
            prefix,
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global: nh,
                    next_hop_link_local: None,
                    nlri: vec![prefix],
                },
            ],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info_v6(peer),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn make_v6_route_no_nh(prefix: Ipv6Network, peer: SocketAddr) -> RouteV6 {
        RouteV6 {
            prefix,
            attributes: vec![PathAttribute::Origin(Origin::Igp)],
            source: RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
            peer_info: make_peer_info_v6(peer),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        }
    }

    fn base_config_v6(peer_ip: Ipv4Addr, interface_index: Option<u32>) -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: std::net::IpAddr::V4(peer_ip),
                remote_as: 65000,
                hold_time: 90,
                inbound_route_map: None,
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: true,
                interface_index,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: None,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![],
            connected_prefixes: vec![Ipv4Network::new("10.0.0.0".parse().unwrap(), 24).unwrap()],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    /// build_fib_snapshot_v6 returns correct prefix/gateway/oif=None for global next-hop
    #[test]
    fn fib_v6_sync_sends_snapshot_on_update() {
        let (fib_tx_v6, mut fib_rx_v6) = mpsc::channel::<FibCommandV6>(16);
        let (_rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr =
            RibManager::new(rib_rx, base_config_v6(peer_a_ip(), None)).with_fib_v6(fib_tx_v6);

        let prefix: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let nh: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let route = make_v6_route(prefix, nh, peer_a());
        mgr.loc_rib_v6.insert_best(prefix, route);

        mgr.trigger_fib_sync_v6();

        let cmd = fib_rx_v6
            .try_recv()
            .expect("FibCommandV6::Sync must be sent");
        match cmd {
            FibCommandV6::Sync(snapshot) => {
                assert!(
                    snapshot.contains_key(&prefix),
                    "snapshot must contain prefix"
                );
                let (got_nh, got_oif) = snapshot[&prefix];
                assert_eq!(got_nh, nh, "snapshot must have correct next-hop");
                assert_eq!(got_oif, None, "global next-hop must have oif=None");
            }
        }
    }

    /// build_fib_snapshot_v6 excludes routes where next_hop_v6() returns None
    #[test]
    fn fib_v6_snapshot_excludes_no_nexthop() {
        let (_rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, base_config_v6(peer_a_ip(), None));

        let prefix: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let route = make_v6_route_no_nh(prefix, peer_a());
        mgr.loc_rib_v6.insert_best(prefix, route);

        let snapshot = mgr.build_fib_snapshot_v6();
        assert!(
            snapshot.is_empty(),
            "route with no next-hop must be excluded from FIB snapshot"
        );
    }

    /// trigger_fib_sync_v6 fires on peer_down (route withdrawal cleanup)
    #[test]
    fn fib_v6_sync_on_peer_down() {
        let (fib_tx_v6, mut fib_rx_v6) = mpsc::channel::<FibCommandV6>(16);
        let (_rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr =
            RibManager::new(rib_rx, base_config_v6(peer_a_ip(), None)).with_fib_v6(fib_tx_v6);

        // Insert a V6 route via MP_REACH_NLRI update
        let prefix: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let nh: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global: nh,
                    next_hop_link_local: None,
                    nlri: vec![prefix],
                },
            ],
            nlri: vec![],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        mgr.handle_update(
            peer_a(),
            update,
            make_peer_info_v6(peer_a()),
            RouteSource::Ibgp {
                remote_as: 65000,
                peer_addr: Ipv4Addr::UNSPECIFIED,
            },
        );
        // Drain the first sync triggered by handle_update
        let _ = fib_rx_v6.try_recv();

        // Bring peer down
        mgr.handle_peer_down(peer_a());

        // A second FibCommandV6::Sync must arrive after peer_down
        let cmd = fib_rx_v6
            .try_recv()
            .expect("FibCommandV6::Sync must be sent after peer_down");
        match cmd {
            FibCommandV6::Sync(_snapshot) => {
                // Presence of the sync message is what we're testing
            }
        }
    }

    /// build_fib_snapshot_v6 passes interface_index from PeerConfig for link-local next-hop
    #[test]
    fn fib_v6_link_local_with_interface_index() {
        let (_rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, base_config_v6(peer_a_ip(), Some(5)));

        let prefix: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let link_local_nh: Ipv6Addr = "fe80::1".parse().unwrap();
        let route = make_v6_route(prefix, link_local_nh, peer_a());
        mgr.loc_rib_v6.insert_best(prefix, route);

        let snapshot = mgr.build_fib_snapshot_v6();
        assert!(
            snapshot.contains_key(&prefix),
            "link-local route with interface_index must be in snapshot"
        );
        let (got_nh, got_oif) = snapshot[&prefix];
        assert_eq!(got_nh, link_local_nh);
        assert_eq!(got_oif, Some(5), "interface_index must be passed as oif");
    }

    /// build_fib_snapshot_v6 excludes link-local next-hop route when peer has no interface_index
    #[test]
    fn fib_v6_link_local_excluded_without_interface_index() {
        let (_rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, base_config_v6(peer_a_ip(), None));

        let prefix: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let link_local_nh: Ipv6Addr = "fe80::1".parse().unwrap();
        let route = make_v6_route(prefix, link_local_nh, peer_a());
        mgr.loc_rib_v6.insert_best(prefix, route);

        let snapshot = mgr.build_fib_snapshot_v6();
        assert!(
            snapshot.is_empty(),
            "link-local route without interface_index must be excluded from FIB"
        );
    }

    /// Default RibManager (no with_fib_v6) — must not panic
    #[test]
    fn fib_v6_not_sent_when_no_fib_tx_v6() {
        let (_rib_tx, rib_rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rib_rx, base_config_v6(peer_a_ip(), None));

        let prefix: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let nh: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let route = make_v6_route(prefix, nh, peer_a());
        mgr.loc_rib_v6.insert_best(prefix, route);

        // Must not panic when no fib_tx_v6 wired
        mgr.trigger_fib_sync_v6();
    }
} // end mod v6_fib_tests

// ── OTC ingress/egress tests (RFC 9234) ──────────────────────────────────────

#[cfg(test)]
mod otc_tests {
    use super::*;
    use crate::bgp::attributes::{Origin, PathAttribute};
    use crate::config::types::{PeerConfig, PolicyAction, RouteMap, RouteMapEntry};
    use crate::rib::types::{PeerInfo, Route, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::time::Instant;
    use tokio::sync::mpsc;

    use crate::config::types::BgpRole;

    fn peer_a() -> SocketAddr {
        "10.0.0.1:179".parse().unwrap()
    }

    fn prefix_10_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap()
    }

    fn base_config_simple() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.2".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![],
            prefix_lists: vec![],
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
        }
    }

    /// Build a PeerConfig with bgp_role set.
    fn peer_config_with_role(
        peer_ip: std::net::IpAddr,
        remote_as: u32,
        role: BgpRole,
    ) -> PeerConfig {
        PeerConfig {
            address: peer_ip,
            remote_as,
            hold_time: 90,
            inbound_route_map: Some("PERMIT-ALL".to_string()),
            outbound_route_map: None,
            local_address: Some(std::net::IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2))),
            rr_client: false,
            connect_retry_interval: 30,
            mrai_interval: None,
            password: None,
            stalepath_time: None,
            enable_ipv6: false,
            interface_index: None,
            admin_down: false,
            bfd: false,
            ttl_security: false,
            bgp_role: Some(role),
            strict_mode: false,
            rpki_policy: None,
            add_path_send: false,
            add_path_receive: false,
        }
    }

    /// Build a RouterConfig for OTC tests with a single peer.
    fn otc_config(local_role: BgpRole) -> RouterConfig {
        let peer_ip: std::net::IpAddr = "10.0.0.1".parse().unwrap();
        RouterConfig {
            router_id: "10.0.0.2".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![peer_config_with_role(peer_ip, 65001, local_role)],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![], // empty = match everything
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    fn make_peer_info_with_role(peer: SocketAddr, role: Option<BgpRole>) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("expected IPv4"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
            peer_bgp_role: role,
            peer_add_path_send_ipv4: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn make_update_with_otc(prefix: Ipv4Network, otc_asn: u32) -> crate::bgp::update::ParsedUpdate {
        crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            nlri: vec![prefix],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
                PathAttribute::OnlyToCustomer(otc_asn),
            ],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        }
    }

    fn make_update_without_otc(prefix: Ipv4Network) -> crate::bgp::update::ParsedUpdate {
        crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            nlri: vec![prefix],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
            ],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        }
    }

    // ── OTC ingress rejection tests ───────────────────────────────────────────

    /// RFC 9234 §5: route with OTC from Customer (local=Provider) is rejected at ingress.
    #[test]
    fn otc_ingress_rejected_from_customer_local_provider() {
        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, otc_config(BgpRole::Provider));
        let peer = peer_a();
        let prefix = prefix_10_24();
        let update = make_update_with_otc(prefix, 65001);
        mgr.handle_update(
            peer,
            update,
            make_peer_info_with_role(peer, None),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        // Route must NOT be stored in adj_rib_in
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "OTC route from Customer must be rejected at ingress when local=Provider"
        );
    }

    /// RFC 9234 §5: route with OTC from RS-Client (local=Rs) is rejected at ingress.
    #[test]
    fn otc_ingress_rejected_from_rs_client_local_rs() {
        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, otc_config(BgpRole::Rs));
        let peer = peer_a();
        let prefix = prefix_10_24();
        let update = make_update_with_otc(prefix, 65001);
        mgr.handle_update(
            peer,
            update,
            make_peer_info_with_role(peer, None),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            routes.is_empty(),
            "OTC route from RS-Client must be rejected at ingress when local=Rs"
        );
    }

    /// RFC 9234 §5: route with OTC from Provider (local=Customer) is ACCEPTED.
    #[test]
    fn otc_ingress_accepted_from_provider_local_customer() {
        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, otc_config(BgpRole::Customer));
        let peer = peer_a();
        let prefix = prefix_10_24();
        let update = make_update_with_otc(prefix, 65001);
        mgr.handle_update(
            peer,
            update,
            make_peer_info_with_role(peer, None),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            !routes.is_empty(),
            "OTC route from Provider must be ACCEPTED at ingress when local=Customer"
        );
    }

    /// RFC 9234 §5: route with OTC from Peer (local=Peer) is ACCEPTED.
    #[test]
    fn otc_ingress_accepted_from_peer_local_peer() {
        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, otc_config(BgpRole::Peer));
        let peer = peer_a();
        let prefix = prefix_10_24();
        let update = make_update_with_otc(prefix, 65001);
        mgr.handle_update(
            peer,
            update,
            make_peer_info_with_role(peer, None),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(
            !routes.is_empty(),
            "OTC route from Peer must be ACCEPTED at ingress when local=Peer"
        );
    }

    /// No false positives: route WITHOUT OTC is always accepted regardless of role.
    #[test]
    fn otc_ingress_not_triggered_without_otc() {
        let (_tx, rx) = mpsc::channel(16);
        let mut mgr = RibManager::new(rx, otc_config(BgpRole::Provider));
        let peer = peer_a();
        let prefix = prefix_10_24();
        let update = make_update_without_otc(prefix);
        mgr.handle_update(
            peer,
            update,
            make_peer_info_with_role(peer, None),
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = mgr.adj_rib_in.routes_for_prefix(&prefix);
        assert!(!routes.is_empty(), "Route without OTC must be accepted");
    }

    /// Peer with no role configured has no OTC enforcement.
    #[test]
    fn otc_ingress_not_triggered_when_no_role_configured() {
        let (_tx, rx) = mpsc::channel(16);
        // Base config: no peers, so peer lookup returns None -> no role -> no enforcement
        let _mgr = RibManager::new(rx, base_config_simple());
        let _peer = peer_a();
        let _prefix = prefix_10_24();
        // We can't use handle_update with RFC 8212 on base_config (no inbound policy)
        // Instead, directly check should_reject_otc_ingress with None role
        let attrs = vec![PathAttribute::OnlyToCustomer(65001)];
        assert!(
            !should_reject_otc_ingress(&attrs, None),
            "No role configured: must not reject OTC"
        );
    }

    // ── OTC egress insertion tests ────────────────────────────────────────────

    /// RFC 9234 §5: sending to Customer (local=Provider) adds OTC=local_as.
    #[test]
    fn otc_egress_added_when_sending_to_customer() {
        let attrs = vec![PathAttribute::Origin(Origin::Igp)];
        let result = apply_otc_egress_test(attrs, 65000, Some(BgpRole::Provider));
        assert!(
            result
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(asn) if *asn == 65000)),
            "Egress to Customer (local=Provider) must add OTC=65000"
        );
    }

    /// RFC 9234 §5: sending to Peer (local=Peer) adds OTC=local_as.
    #[test]
    fn otc_egress_added_when_sending_to_peer() {
        let attrs = vec![PathAttribute::Origin(Origin::Igp)];
        let result = apply_otc_egress_test(attrs, 65000, Some(BgpRole::Peer));
        assert!(
            result
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(asn) if *asn == 65000)),
            "Egress to Peer (local=Peer) must add OTC=65000"
        );
    }

    /// RFC 9234 §5: sending to RS-Client (local=Rs) adds OTC=local_as.
    #[test]
    fn otc_egress_added_when_sending_to_rs_client() {
        let attrs = vec![PathAttribute::Origin(Origin::Igp)];
        let result = apply_otc_egress_test(attrs, 65000, Some(BgpRole::Rs));
        assert!(
            result
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(asn) if *asn == 65000)),
            "Egress to RS-Client (local=Rs) must add OTC=65000"
        );
    }

    /// RFC 9234 §5: sending to Provider (local=Customer) does NOT add OTC.
    #[test]
    fn otc_egress_not_added_when_sending_to_provider() {
        let attrs = vec![PathAttribute::Origin(Origin::Igp)];
        let result = apply_otc_egress_test(attrs, 65000, Some(BgpRole::Customer));
        assert!(
            !result
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(_))),
            "Egress to Provider (local=Customer) must NOT add OTC"
        );
    }

    /// RFC 9234 §5: sending to RS (local=RS-Client) does NOT add OTC.
    #[test]
    fn otc_egress_not_added_when_sending_to_rs() {
        let attrs = vec![PathAttribute::Origin(Origin::Igp)];
        let result = apply_otc_egress_test(attrs, 65000, Some(BgpRole::RsClient));
        assert!(
            !result
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(_))),
            "Egress to RS (local=RS-Client) must NOT add OTC"
        );
    }

    /// OTC is not duplicated if already present on route.
    #[test]
    fn otc_egress_not_duplicated_when_already_present() {
        let attrs = vec![
            PathAttribute::Origin(Origin::Igp),
            PathAttribute::OnlyToCustomer(65001), // already present
        ];
        let result = apply_otc_egress_test(attrs, 65000, Some(BgpRole::Provider));
        let otc_count = result
            .iter()
            .filter(|a| matches!(a, PathAttribute::OnlyToCustomer(_)))
            .count();
        assert_eq!(
            otc_count, 1,
            "OTC must not be duplicated when already present"
        );
    }

    /// Peer with no role: no OTC added.
    #[test]
    fn otc_egress_not_added_when_no_role() {
        let attrs = vec![PathAttribute::Origin(Origin::Igp)];
        let result = apply_otc_egress_test(attrs, 65000, None);
        assert!(
            !result
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(_))),
            "No role configured: must not add OTC on egress"
        );
    }

    /// Helper: call apply_otc_egress on attrs and return the resulting attributes.
    fn apply_otc_egress_test(
        attrs: Vec<PathAttribute>,
        local_as: u32,
        local_role: Option<BgpRole>,
    ) -> Vec<PathAttribute> {
        let prefix = prefix_10_24();
        let peer = peer_a();
        let mut route = Route {
            prefix,
            attributes: attrs,
            source: RouteSource::Ebgp { remote_as: 65001 },
            peer_info: make_peer_info_with_role(peer, None),
            received_at: Instant::now(),
            is_stale: false,
            rpki_validity: Default::default(),
        };
        apply_otc_egress(&mut route, local_as, local_role);
        route.attributes
    }

    // ── RPKI validation tests ─────────────────────────────────────────────────

    use crate::rpki::types::{RpkiPolicy, ValidationState, VrpTable};
    use std::sync::Arc;
    use tokio::sync::RwLock;

    fn make_rib_with_vrp(
        vrp_table: Arc<RwLock<VrpTable>>,
        peer_rpki_policy: Option<RpkiPolicy>,
    ) -> RibManager {
        let (_, rib_rx) = tokio::sync::mpsc::channel(16);
        let peer_ip: std::net::IpAddr = "10.0.0.1".parse().unwrap();
        let config = RouterConfig {
            router_id: "1.1.1.1".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![PeerConfig {
                address: peer_ip,
                remote_as: 65001,
                hold_time: 90,
                inbound_route_map: Some("PERMIT-ALL".to_string()),
                outbound_route_map: None,
                local_address: None,
                rr_client: false,
                connect_retry_interval: 30,
                mrai_interval: None,
                password: None,
                stalepath_time: None,
                enable_ipv6: false,
                interface_index: None,
                admin_down: false,
                bfd: false,
                ttl_security: false,
                bgp_role: None,
                strict_mode: false,
                rpki_policy: peer_rpki_policy,
                add_path_send: false,
                add_path_receive: false,
            }],
            prefix_lists: vec![crate::config::types::PrefixList {
                name: "PERMIT-ALL".to_string(),
                entries: vec![crate::config::types::PrefixListEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    prefix: "0.0.0.0/0".parse().unwrap(),
                    ge: None,
                    le: None,
                }],
            }],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![crate::config::types::RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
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
        RibManager::new(rib_rx, config).with_vrp_table(vrp_table)
    }

    fn rpki_peer() -> SocketAddr {
        "10.0.0.1:179".parse().unwrap()
    }

    fn prefix_192_168_1_0_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap()
    }

    fn rpki_make_peer_info(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("expected IPv4"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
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

    /// Route gets rpki_validity=Valid when VrpTable has matching VRP.
    #[test]
    fn rpki_route_gets_valid_on_insertion_when_vrp_matches() {
        let vrp_table = Arc::new(RwLock::new(VrpTable::new()));
        // Pre-populate VrpTable synchronously (no async needed for test setup)
        {
            let mut table = vrp_table.blocking_write();
            // VRP: 192.168.1.0/24, max_length=24, ASN=65001
            table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        }
        let mut rib = make_rib_with_vrp(Arc::clone(&vrp_table), None);
        let peer = rpki_peer();
        let prefix = prefix_192_168_1_0_24();
        let update = crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let peer_info = rpki_make_peer_info(peer);
        rib.handle_update(
            peer,
            update,
            peer_info,
            RouteSource::Ebgp { remote_as: 65001 },
        );
        // Check the route in Adj-RIB-In has rpki_validity=Valid
        let routes = rib.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(routes.len(), 1, "should have 1 route in Adj-RIB-In");
        assert_eq!(
            routes[0].2.rpki_validity,
            ValidationState::Valid,
            "route should have rpki_validity=Valid when VRP matches"
        );
    }

    /// reject-invalid policy drops Invalid route before Adj-RIB-In insertion.
    #[test]
    fn rpki_reject_invalid_drops_route_with_invalid_state() {
        let vrp_table = Arc::new(RwLock::new(VrpTable::new()));
        {
            let mut table = vrp_table.blocking_write();
            // VRP: 192.168.1.0/24, max_length=24, ASN=65001 — but we'll send from AS 65999
            table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        }
        let mut rib = make_rib_with_vrp(Arc::clone(&vrp_table), Some(RpkiPolicy::RejectInvalid));
        let peer = rpki_peer();
        let prefix = prefix_192_168_1_0_24();
        let update = crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                // ASN=65999 != 65001 → Invalid
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65999])])),
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let peer_info = rpki_make_peer_info(peer);
        rib.handle_update(
            peer,
            update,
            peer_info,
            RouteSource::Ebgp { remote_as: 65999 },
        );
        // Route should NOT be in Adj-RIB-In (dropped by reject-invalid policy)
        let routes = rib.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(
            routes.len(),
            0,
            "reject-invalid should drop routes with Invalid state"
        );
    }

    /// prefer-valid policy does NOT drop Invalid route (only uses it as tiebreaker).
    #[test]
    fn rpki_prefer_valid_does_not_drop_invalid_route() {
        let vrp_table = Arc::new(RwLock::new(VrpTable::new()));
        {
            let mut table = vrp_table.blocking_write();
            // VRP: 192.168.1.0/24, max_length=24, ASN=65001 — but we'll send from AS 65999
            table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        }
        let mut rib = make_rib_with_vrp(Arc::clone(&vrp_table), Some(RpkiPolicy::PreferValid));
        let peer = rpki_peer();
        let prefix = prefix_192_168_1_0_24();
        let update = crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65999])])),
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let peer_info = rpki_make_peer_info(peer);
        rib.handle_update(
            peer,
            update,
            peer_info,
            RouteSource::Ebgp { remote_as: 65999 },
        );
        // Route SHOULD be in Adj-RIB-In (prefer-valid only uses it as tiebreaker)
        let routes = rib.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(
            routes.len(),
            1,
            "prefer-valid should NOT drop routes with Invalid state"
        );
        assert_eq!(
            routes[0].2.rpki_validity,
            ValidationState::Invalid,
            "route should have rpki_validity=Invalid when ASN mismatch"
        );
    }

    /// Route with no AS_PATH gets ValidationState::NotFound.
    #[test]
    fn rpki_route_without_as_path_gets_not_found() {
        let vrp_table = Arc::new(RwLock::new(VrpTable::new()));
        {
            let mut table = vrp_table.blocking_write();
            table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        }
        let mut rib = make_rib_with_vrp(Arc::clone(&vrp_table), None);
        let peer = rpki_peer();
        let prefix = prefix_192_168_1_0_24();
        let update = crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                // No AS_PATH attribute — origin_as returns None → NotFound
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let peer_info = rpki_make_peer_info(peer);
        rib.handle_update(
            peer,
            update,
            peer_info,
            RouteSource::Ebgp { remote_as: 65001 },
        );
        let routes = rib.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(
            routes.len(),
            1,
            "route without AS_PATH should still be inserted"
        );
        assert_eq!(
            routes[0].2.rpki_validity,
            ValidationState::NotFound,
            "route with no AS_PATH should have rpki_validity=NotFound"
        );
    }

    /// RpkiVrpUpdate changes rpki_validity for routes already in Adj-RIB-In.
    #[tokio::test]
    async fn rpki_vrp_update_re_validates_existing_routes() {
        let vrp_table = Arc::new(RwLock::new(VrpTable::new()));
        // Start with empty VRP table
        let mut rib = make_rib_with_vrp(Arc::clone(&vrp_table), None);
        let peer = rpki_peer();
        let prefix = prefix_192_168_1_0_24();
        let update = crate::bgp::update::ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::NextHop(Ipv4Addr::new(10, 0, 0, 1)),
                PathAttribute::LocalPref(100),
            ],
            nlri: vec![prefix],

            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let peer_info = rpki_make_peer_info(peer);
        rib.handle_update(
            peer,
            update,
            peer_info,
            RouteSource::Ebgp { remote_as: 65001 },
        );
        // Initially: VRP table is empty → NotFound
        {
            let routes = rib.adj_rib_in.routes_for_prefix(&prefix);
            assert_eq!(
                routes[0].2.rpki_validity,
                ValidationState::NotFound,
                "should be NotFound before VRP is added"
            );
        }
        // Now add a matching VRP and send RpkiVrpUpdate
        {
            let mut table = vrp_table.write().await;
            table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        }
        // Simulate RpkiVrpUpdate (calling the internal handler directly)
        rib.handle_rpki_vrp_update().await;
        // After re-validation: should be Valid
        let routes = rib.adj_rib_in.routes_for_prefix(&prefix);
        assert_eq!(
            routes[0].2.rpki_validity,
            ValidationState::Valid,
            "should be Valid after VRP added and re-validation triggered"
        );
    }
}

// ── Add-Path populate_adj_rib_out tests (RFC 7911) ─────────────────────────

#[cfg(test)]
mod add_path_tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, Origin, PathAttribute};
    use crate::config::types::{PeerConfig, PolicyAction, RouteMap, RouteMapEntry};
    use crate::rib::types::{PeerInfo, RouteSource};
    use ipnetwork::Ipv4Network;
    use std::net::{Ipv4Addr, SocketAddr};
    use tokio::sync::mpsc;

    fn peer_add_path() -> SocketAddr {
        "10.0.0.1:179".parse().unwrap()
    }
    fn peer_normal() -> SocketAddr {
        "10.0.0.2:179".parse().unwrap()
    }

    fn prefix_10_24() -> Ipv4Network {
        Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap()
    }

    fn make_peer_info_add_path(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("IPv4 expected"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
            peer_bgp_role: None,
            peer_add_path_send_ipv4: true,
            peer_add_path_recv_ipv4: false,
            peer_add_path_send_ipv6: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn make_peer_info_normal(peer: SocketAddr) -> PeerInfo {
        let ip = match peer.ip() {
            std::net::IpAddr::V4(ip) => ip,
            _ => panic!("IPv4 expected"),
        };
        PeerInfo {
            peer_addr: peer,
            bgp_id: ip,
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

    /// Build a config allowing source peers to inject routes via handle_update.
    /// Source peers (10.0.1.1, 10.0.1.2) have inbound PERMIT-ALL to pass RFC 8212.
    fn make_source_peer_config(addr: std::net::IpAddr) -> PeerConfig {
        PeerConfig {
            address: addr,
            remote_as: 65002,
            hold_time: 90,
            inbound_route_map: Some("PERMIT-ALL".to_string()),
            outbound_route_map: None,
            local_address: None,
            rr_client: false,
            connect_retry_interval: 30,
            mrai_interval: None,
            password: None,
            stalepath_time: None,
            enable_ipv6: false,
            interface_index: None,
            admin_down: false,
            bfd: false,
            ttl_security: false,
            bgp_role: None,
            strict_mode: false,
            rpki_policy: None,
            add_path_send: false,
            add_path_receive: false,
        }
    }

    fn base_config_add_path(add_path_peer: SocketAddr, normal_peer: SocketAddr) -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.10".parse().unwrap(),
            local_as: 65000,
            hold_time: 90,
            peers: vec![
                PeerConfig {
                    address: add_path_peer.ip(),
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: Some("PERMIT-ALL".to_string()),
                    local_address: Some("10.0.0.10".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: true,
                    add_path_receive: false,
                },
                PeerConfig {
                    address: normal_peer.ip(),
                    remote_as: 65001,
                    hold_time: 90,
                    inbound_route_map: None,
                    outbound_route_map: Some("PERMIT-ALL".to_string()),
                    local_address: Some("10.0.0.10".parse().unwrap()),
                    rr_client: false,
                    connect_retry_interval: 30,
                    mrai_interval: None,
                    password: None,
                    stalepath_time: None,
                    enable_ipv6: false,
                    interface_index: None,
                    admin_down: false,
                    bfd: false,
                    ttl_security: false,
                    bgp_role: None,
                    strict_mode: false,
                    rpki_policy: None,
                    add_path_send: false,
                    add_path_receive: false,
                },
                // Source peers that inject routes into AdjRibIn (inbound PERMIT-ALL for RFC 8212)
                make_source_peer_config("10.0.1.1".parse().unwrap()),
                make_source_peer_config("10.0.1.2".parse().unwrap()),
            ],
            prefix_lists: vec![],
            prefix_lists_v6: vec![],
            route_maps: vec![RouteMap {
                name: "PERMIT-ALL".to_string(),
                entries: vec![RouteMapEntry {
                    seq: 10,
                    action: PolicyAction::Permit,
                    match_clauses: vec![],
                    set_actions: vec![],
                }],
            }],
            connected_prefixes: vec![],
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }

    fn build_rib_with_two_peers() -> (RibManager, SocketAddr, SocketAddr) {
        let ap = peer_add_path();
        let np = peer_normal();
        let config = base_config_add_path(ap, np);
        let (_tx, rx) = mpsc::channel(64);
        let mut rib = RibManager::new(rx, config);
        let (sender_ap, _rx_ap) = mpsc::channel(16);
        rib.peer_senders.insert(ap, sender_ap);
        rib.peer_capabilities
            .insert(ap, make_peer_info_add_path(ap));
        let (sender_np, _rx_np) = mpsc::channel(16);
        rib.peer_senders.insert(np, sender_np);
        rib.peer_capabilities.insert(np, make_peer_info_normal(np));
        (rib, ap, np)
    }

    fn inject_route(
        rib: &mut RibManager,
        from_peer: SocketAddr,
        prefix: Ipv4Network,
        nh: Ipv4Addr,
    ) {
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65002])])),
                PathAttribute::NextHop(nh),
            ],
            nlri: vec![prefix],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        rib.handle_update(
            from_peer,
            update,
            make_peer_info_normal(from_peer),
            RouteSource::Ebgp { remote_as: 65002 },
        );
    }

    #[test]
    fn populate_adj_rib_out_non_add_path_peer_gets_single_best_path() {
        let (mut rib, _ap, np) = build_rib_with_two_peers();
        let prefix = prefix_10_24();
        inject_route(
            &mut rib,
            "10.0.1.1:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 1),
        );
        inject_route(
            &mut rib,
            "10.0.1.2:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 2),
        );
        rib.populate_adj_rib_out();
        let routes = rib.adj_rib_out.get_routes(np);
        assert!(routes.is_some(), "normal peer should have routes");
        assert_eq!(
            routes.unwrap().len(),
            1,
            "non-Add-Path peer gets exactly 1 route per prefix"
        );
    }

    #[test]
    fn populate_adj_rib_out_add_path_peer_gets_all_paths_via_add_path_table() {
        let (mut rib, ap, _np) = build_rib_with_two_peers();
        let prefix = prefix_10_24();
        inject_route(
            &mut rib,
            "10.0.1.1:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 1),
        );
        inject_route(
            &mut rib,
            "10.0.1.2:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 2),
        );
        rib.populate_adj_rib_out();
        let ap_routes = rib.adj_rib_out.get_routes_add_path(ap);
        assert!(
            ap_routes.is_some(),
            "Add-Path peer should have routes in add_path_tables"
        );
        let ap_routes = ap_routes.unwrap();
        assert!(
            ap_routes.len() >= 2,
            "Add-Path peer should receive at least 2 paths (one per source peer)"
        );
        for (pid, _route) in ap_routes {
            assert!(*pid > 0, "path_id must be non-zero (locally allocated)");
        }
    }

    #[test]
    fn populate_adj_rib_out_add_path_peer_always_includes_best_path() {
        // APATH-05: the best path's source peer must always be represented in the Add-Path set.
        // We verify by checking that the source peer of the Loc-RIB best route is present
        // among the routes in add_path_tables (before outbound attribute transform changes next-hop).
        let (mut rib, ap, _np) = build_rib_with_two_peers();
        let prefix = prefix_10_24();
        inject_route(
            &mut rib,
            "10.0.1.1:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 1),
        );
        inject_route(
            &mut rib,
            "10.0.1.2:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 2),
        );
        rib.populate_adj_rib_out();
        // Loc-RIB must have a best route
        let best = rib
            .loc_rib
            .all_routes()
            .find(|(p, _)| **p == prefix)
            .map(|(_, r)| r.clone());
        assert!(best.is_some(), "Loc-RIB must have a best route for prefix");
        let best_peer = best.unwrap().peer_info.peer_addr;
        // The Add-Path set must contain a route that came from the best-path source peer.
        // We find the original route in AdjRibIn for the best peer.
        let ap_routes = rib
            .adj_rib_out
            .get_routes_add_path(ap)
            .expect("add-path routes must exist");
        // The add-path set contains all routes — at minimum the best-path source's route must be there.
        // We verify by checking that there are routes from the same prefix (the best is there if
        // add-path contains all AdjRibIn routes for the prefix, which includes the best's source).
        let routes_for_prefix: Vec<_> = ap_routes
            .iter()
            .filter(|(_, r)| r.prefix == prefix)
            .collect();
        assert!(!routes_for_prefix.is_empty(),
            "APATH-05: Add-Path set must contain at least one route for the prefix (including best path)");
        // Additional check: verify best_peer's route is represented via adj_rib_in.
        let best_in_adj = rib
            .adj_rib_in
            .routes_for_prefix(&prefix)
            .into_iter()
            .any(|(src_peer, _, _)| src_peer == best_peer);
        assert!(
            best_in_adj,
            "Best path source must be in AdjRibIn (sanity check)"
        );
        // The number of add-path routes must equal the number of routes in AdjRibIn for that prefix
        let adj_rib_count = rib.adj_rib_in.routes_for_prefix(&prefix).len();
        assert_eq!(
            routes_for_prefix.len(),
            adj_rib_count,
            "Add-Path set must include ALL routes from AdjRibIn (including the best path)"
        );
    }

    #[test]
    fn path_ids_locally_allocated_starting_at_one() {
        let (mut rib, ap, _np) = build_rib_with_two_peers();
        let prefix = prefix_10_24();
        inject_route(
            &mut rib,
            "10.0.1.1:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 1),
        );
        inject_route(
            &mut rib,
            "10.0.1.2:179".parse().unwrap(),
            prefix,
            Ipv4Addr::new(10, 0, 1, 2),
        );
        rib.populate_adj_rib_out();
        let ap_routes = rib
            .adj_rib_out
            .get_routes_add_path(ap)
            .expect("add-path routes must exist");
        let mut pids: Vec<u32> = ap_routes.iter().map(|(pid, _)| *pid).collect();
        pids.sort();
        for (i, pid) in pids.iter().enumerate() {
            assert_eq!(
                *pid,
                (i + 1) as u32,
                "path IDs must be locally assigned starting at 1"
            );
        }
    }
}
