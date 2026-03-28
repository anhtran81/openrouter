pub mod openrouter_v1 {
    tonic::include_proto!("openrouter.v1");

    pub const FILE_DESCRIPTOR_SET: &[u8] =
        tonic::include_file_descriptor_set!("openrouter_descriptor");
}

use crate::management::commands::{ManagementCommand, OperationalState as OpsState};
use openrouter_v1::management_service_server::ManagementService;
use openrouter_v1::{
    BfdPeerState, ClearPeerRequest, ClearPeerResponse, EditConfigRequest, EditConfigResponse,
    GetBfdPeersRequest, GetBfdPeersResponse, GetConfigRequest, GetConfigResponse, GetRequest,
    GetResponse, GetRpkiStateRequest, GetRpkiStateResponse, ReloadConfigRequest,
    ReloadConfigResponse, SaveConfigRequest, SaveConfigResponse, ShowDiffRequest, ShowDiffResponse,
    SoftReconfigInRequest, SoftReconfigInResponse,
};
use tokio::sync::mpsc;
use tonic::{Request, Response, Status};

pub(crate) struct ManagementServer {
    management_tx: mpsc::Sender<ManagementCommand>,
}

impl ManagementServer {
    pub(crate) fn new(management_tx: mpsc::Sender<ManagementCommand>) -> Self {
        Self { management_tx }
    }
}

#[tonic::async_trait]
impl ManagementService for ManagementServer {
    async fn get_config(
        &self,
        _request: Request<GetConfigRequest>,
    ) -> Result<Response<GetConfigResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::GetConfig { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        let config = reply_rx
            .await
            .map_err(|_| Status::internal("no response from router"))?;
        Ok(Response::new(GetConfigResponse {
            config: Some(router_config_to_proto(config)),
        }))
    }

    async fn edit_config(
        &self,
        request: Request<EditConfigRequest>,
    ) -> Result<Response<EditConfigResponse>, Status> {
        let proto_config = request
            .into_inner()
            .config
            .ok_or_else(|| Status::invalid_argument("config field required"))?;
        let new_config = router_config_from_proto(proto_config)
            .map_err(|e| Status::invalid_argument(format!("invalid config: {e}")))?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::EditConfig {
                new_config,
                reply_tx,
            })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        match reply_rx
            .await
            .map_err(|_| Status::internal("no response"))?
        {
            Ok(()) => Ok(Response::new(EditConfigResponse {
                success: true,
                error: String::new(),
            })),
            Err(e) => Ok(Response::new(EditConfigResponse {
                success: false,
                error: e,
            })),
        }
    }

    async fn get(&self, _request: Request<GetRequest>) -> Result<Response<GetResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::GetOperationalState { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        let ops = reply_rx
            .await
            .map_err(|_| Status::internal("no response from router"))?;
        Ok(Response::new(ops_state_to_proto_response(ops)))
    }

    async fn save_config(
        &self,
        _request: Request<SaveConfigRequest>,
    ) -> Result<Response<SaveConfigResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::SaveConfig { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        match reply_rx
            .await
            .map_err(|_| Status::internal("no response"))?
        {
            Ok(()) => Ok(Response::new(SaveConfigResponse {
                success: true,
                error: String::new(),
            })),
            Err(e) => Ok(Response::new(SaveConfigResponse {
                success: false,
                error: e,
            })),
        }
    }

    async fn show_diff(
        &self,
        _request: Request<ShowDiffRequest>,
    ) -> Result<Response<ShowDiffResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::ShowDiff { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        match reply_rx
            .await
            .map_err(|_| Status::internal("no response"))?
        {
            Ok(diff) => Ok(Response::new(ShowDiffResponse {
                diff,
                error: String::new(),
            })),
            Err(e) => Ok(Response::new(ShowDiffResponse {
                diff: String::new(),
                error: e,
            })),
        }
    }

    async fn reload_config(
        &self,
        _request: Request<ReloadConfigRequest>,
    ) -> Result<Response<ReloadConfigResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::ReloadConfig { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        match reply_rx
            .await
            .map_err(|_| Status::internal("no response"))?
        {
            Ok(()) => Ok(Response::new(ReloadConfigResponse {
                success: true,
                error: String::new(),
            })),
            Err(e) => Ok(Response::new(ReloadConfigResponse {
                success: false,
                error: e,
            })),
        }
    }

    async fn get_bfd_peers(
        &self,
        _request: Request<GetBfdPeersRequest>,
    ) -> Result<Response<GetBfdPeersResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::GetBfdPeers { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        let peers: Vec<crate::bfd::manager::BfdPeerInfo> = reply_rx
            .await
            .map_err(|_| Status::internal("reply channel closed"))?;
        let proto_peers = peers
            .into_iter()
            .map(|p| BfdPeerState {
                peer_address: p.peer_address.to_string(),
                local_discriminator: p.local_discriminator,
                remote_discriminator: p.remote_discriminator,
                state: p.state,
                tx_interval_ms: p.tx_interval_ms,
                rx_interval_ms: p.rx_interval_ms,
                detect_mult: p.detect_mult as u32,
                packets_sent: p.packets_sent,
                packets_received: p.packets_received,
            })
            .collect();
        Ok(Response::new(GetBfdPeersResponse { peers: proto_peers }))
    }

    async fn clear_peer(
        &self,
        request: Request<ClearPeerRequest>,
    ) -> Result<Response<ClearPeerResponse>, Status> {
        let req = request.into_inner();
        let peer_str = req.peer_address;
        let reason = req.shutdown_reason;
        // Append :179 if no port specified
        let addr_str = if peer_str.contains(':') {
            peer_str.clone()
        } else {
            format!("{}:179", peer_str)
        };
        let peer_addr: std::net::SocketAddr = addr_str.parse().map_err(|e| {
            Status::invalid_argument(format!("invalid peer_address '{}': {}", peer_str, e))
        })?;

        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::ShutdownPeerWithReason {
                peer_addr,
                reason,
                reply_tx,
            })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        match reply_rx
            .await
            .map_err(|_| Status::internal("no response from router"))?
        {
            Ok(()) => Ok(Response::new(ClearPeerResponse {
                success: true,
                error: String::new(),
            })),
            Err(e) => Ok(Response::new(ClearPeerResponse {
                success: false,
                error: e,
            })),
        }
    }

    async fn soft_reconfig_in(
        &self,
        request: Request<SoftReconfigInRequest>,
    ) -> Result<Response<SoftReconfigInResponse>, Status> {
        let peer_str = request.into_inner().peer_address;
        // Append :179 if no port specified
        let addr_str = if peer_str.contains(':') {
            peer_str.clone()
        } else {
            format!("{}:179", peer_str)
        };
        let peer_addr: std::net::SocketAddr = addr_str.parse().map_err(|e| {
            Status::invalid_argument(format!("invalid peer_address '{}': {}", peer_str, e))
        })?;

        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::SoftReconfigIn {
                peer_addr,
                reply_tx,
            })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        match reply_rx
            .await
            .map_err(|_| Status::internal("no response from router"))?
        {
            Ok(()) => Ok(Response::new(SoftReconfigInResponse {
                success: true,
                error: String::new(),
            })),
            Err(e) => Ok(Response::new(SoftReconfigInResponse {
                success: false,
                error: e,
            })),
        }
    }

    async fn get_rpki_state(
        &self,
        _request: Request<GetRpkiStateRequest>,
    ) -> Result<Response<GetRpkiStateResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::GetRpkiState { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        let state = reply_rx
            .await
            .map_err(|_| Status::internal("no response from router"))?;
        Ok(Response::new(GetRpkiStateResponse {
            connection_state: state.connection_state,
            vrp_count: state.vrp_count,
            session_id: state.session_id as u32,
            last_serial: state.last_serial,
            stale: state.stale,
        }))
    }
}

// ── Conversion helpers (RouterConfig ↔ proto) ────────────────────────────────

pub(crate) fn router_config_to_proto(
    config: crate::config::types::RouterConfig,
) -> openrouter_v1::RouterConfigProto {
    use openrouter_v1::PeerConfigProto;
    openrouter_v1::RouterConfigProto {
        router_id: config.router_id.to_string(),
        local_as: config.local_as,
        hold_time: config.hold_time,
        cluster_id: config
            .cluster_id
            .map(|id| id.to_string())
            .unwrap_or_default(),
        peers: config
            .peers
            .into_iter()
            .map(|p| PeerConfigProto {
                address: p.address.to_string(),
                remote_as: p.remote_as,
                hold_time: p.hold_time,
                inbound_route_map: p.inbound_route_map.unwrap_or_default(),
                outbound_route_map: p.outbound_route_map.unwrap_or_default(),
                local_address: p.local_address.map(|a| a.to_string()).unwrap_or_default(),
                rr_client: p.rr_client,
                admin_down: p.admin_down,
            })
            .collect(),
    }
}

pub(crate) fn router_config_from_proto(
    proto: openrouter_v1::RouterConfigProto,
) -> Result<crate::config::types::RouterConfig, String> {
    use crate::config::types::PeerConfig;
    let router_id = proto
        .router_id
        .parse::<std::net::Ipv4Addr>()
        .map_err(|e| format!("invalid router_id: {e}"))?;
    let cluster_id = if proto.cluster_id.is_empty() {
        None
    } else {
        Some(
            proto
                .cluster_id
                .parse::<std::net::Ipv4Addr>()
                .map_err(|e| format!("invalid cluster_id: {e}"))?,
        )
    };
    let peers = proto
        .peers
        .into_iter()
        .map(|p| -> Result<PeerConfig, String> {
            Ok(PeerConfig {
                address: p
                    .address
                    .parse()
                    .map_err(|e| format!("invalid peer address: {e}"))?,
                remote_as: p.remote_as,
                hold_time: p.hold_time,
                inbound_route_map: if p.inbound_route_map.is_empty() {
                    None
                } else {
                    Some(p.inbound_route_map)
                },
                outbound_route_map: if p.outbound_route_map.is_empty() {
                    None
                } else {
                    Some(p.outbound_route_map)
                },
                local_address: if p.local_address.is_empty() {
                    None
                } else {
                    Some(
                        p.local_address
                            .parse()
                            .map_err(|e| format!("invalid local_address: {e}"))?,
                    )
                },
                rr_client: p.rr_client,
                admin_down: p.admin_down,
                connect_retry_interval: 30, // not in proto — TOML-only config, use default
                mrai_interval: None,        // not in proto — TOML-only config, use RFC default
                password: None,             // not in proto — TOML-only config
                stalepath_time: None,       // not in proto — TOML-only config
                enable_ipv6: false,         // not in proto — TOML-only config, default IPv4-only
                interface_index: None,      // not in proto — TOML-only config, default None
                bfd: false,                 // not in proto — TOML-only config, default false
                ttl_security: false,        // not in proto — TOML-only config, default false
                bgp_role: None,             // not in proto — TOML-only config, default None
                strict_mode: false,         // not in proto — TOML-only config, default false
                rpki_policy: None,          // not in proto — TOML-only config, default None
                add_path_send: false,       // not in proto — TOML-only config, default false
                add_path_receive: false,    // not in proto — TOML-only config, default false
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(crate::config::types::RouterConfig {
        router_id,
        local_as: proto.local_as,
        hold_time: proto.hold_time,
        peers,
        prefix_lists: vec![], // prefix_lists not in proto for v1 (set via TOML only)
        prefix_lists_v6: vec![], // prefix_lists_v6 not in proto for v1 (set via TOML only)
        route_maps: vec![],   // route_maps not in proto for v1 (set via TOML only)
        connected_prefixes: vec![],
        cluster_id,
        management_addr: None,
        always_compare_med: false, // not in proto — TOML-only config, use default
        restart_time: None,        // not in proto — TOML-only config
        selection_deferral_time: None, // not in proto — TOML-only config
        is_restarting: false,      // not in proto — set programmatically at startup
        rpki_cache: None,          // not in proto — TOML-only config, default None
    })
}

fn ops_state_to_proto_response(ops: OpsState) -> GetResponse {
    use openrouter_v1::{BgpNeighborSummary, OperationalState, RibEntry};
    GetResponse {
        state: Some(OperationalState {
            neighbors: ops
                .neighbors
                .into_iter()
                .map(|n| BgpNeighborSummary {
                    peer_address: n.peer_address,
                    state: n.session_state,
                    prefixes_received: n.prefixes_received,
                    negotiated_hold_time: n.negotiated_hold_time,
                    stale_route_count: n.stale_route_count,
                    stalepath_timer_remaining: n.stalepath_timer_remaining,
                    gr_state: n.gr_state,
                    tcp_md5_enabled: n.tcp_md5_enabled,
                    last_shutdown_reason: n.last_shutdown_reason.unwrap_or_default(),
                    bgp_role: n.bgp_role,
                    peer_bgp_role: n.peer_bgp_role,
                })
                .collect(),
            loc_rib: ops
                .loc_rib
                .into_iter()
                .map(
                    |(prefix, next_hop, as_path, local_pref, rpki_validity)| RibEntry {
                        prefix,
                        next_hop,
                        as_path,
                        local_pref,
                        rpki_validity,
                    },
                )
                .collect(),
            selection_deferral_time: ops.selection_deferral_time,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management::commands::{NeighborState, OperationalState as OpsState};
    use tokio::sync::mpsc;

    #[test]
    fn management_server_constructs_without_panic() {
        let (tx, _rx) = mpsc::channel(8);
        let _server = ManagementServer::new(tx);
    }

    /// TDD: NeighborState with bgp_role and peer_bgp_role round-trips through gRPC proto.
    #[test]
    fn neighbor_state_bgp_role_round_trips_through_proto() {
        let ops = OpsState {
            neighbors: vec![NeighborState {
                peer_address: "10.0.0.1:179".to_string(),
                session_state: "Established".to_string(),
                prefixes_received: 5,
                negotiated_hold_time: 90,
                stale_route_count: 0,
                stalepath_timer_remaining: 0,
                gr_state: "normal".to_string(),
                tcp_md5_enabled: false,
                last_shutdown_reason: None,
                bgp_role: "provider".to_string(),
                peer_bgp_role: "customer".to_string(),
            }],
            loc_rib: vec![],
            selection_deferral_time: 0,
        };
        let response = ops_state_to_proto_response(ops);
        let neighbors = response.state.unwrap().neighbors;
        assert_eq!(neighbors.len(), 1);
        assert_eq!(neighbors[0].bgp_role, "provider");
        assert_eq!(neighbors[0].peer_bgp_role, "customer");
    }

    /// TDD: NeighborState with no role configured shows empty strings in proto.
    #[test]
    fn neighbor_state_no_role_shows_empty_strings_in_proto() {
        let ops = OpsState {
            neighbors: vec![NeighborState {
                peer_address: "10.0.0.2:179".to_string(),
                session_state: "Idle".to_string(),
                prefixes_received: 0,
                negotiated_hold_time: 0,
                stale_route_count: 0,
                stalepath_timer_remaining: 0,
                gr_state: "not_capable".to_string(),
                tcp_md5_enabled: false,
                last_shutdown_reason: None,
                bgp_role: String::new(),
                peer_bgp_role: String::new(),
            }],
            loc_rib: vec![],
            selection_deferral_time: 0,
        };
        let response = ops_state_to_proto_response(ops);
        let neighbors = response.state.unwrap().neighbors;
        assert_eq!(neighbors.len(), 1);
        assert_eq!(neighbors[0].bgp_role, "");
        assert_eq!(neighbors[0].peer_bgp_role, "");
    }
}
