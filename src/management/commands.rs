use crate::bfd::manager::BfdPeerInfo;
use crate::config::types::RouterConfig;
use tokio::sync::oneshot;

/// Per-peer operational state for gRPC Get response.
#[derive(Debug, Clone, Default)]
pub(crate) struct NeighborState {
    pub peer_address: String,
    pub session_state: String,
    pub prefixes_received: u64,
    pub negotiated_hold_time: u32,
    pub stale_route_count: u32,
    pub stalepath_timer_remaining: u32,
    pub gr_state: String,
    pub tcp_md5_enabled: bool,
    /// RFC 9003: last received shutdown reason from Cease NOTIFICATION.
    pub last_shutdown_reason: Option<String>,
    /// RFC 9234: locally configured BGP Role for this peer (empty string = not configured).
    pub bgp_role: String,
    /// RFC 9234: BGP Role the peer advertised in its OPEN message (empty string = not advertised).
    pub peer_bgp_role: String,
}

/// Operational state snapshot for gRPC Get response.
#[derive(Debug, Clone, Default)]
pub(crate) struct OperationalState {
    pub neighbors: Vec<NeighborState>,
    /// Loc-RIB entries as (prefix_string, next_hop_string, as_path_string, local_pref, rpki_validity)
    pub loc_rib: Vec<(String, String, String, u32, String)>,
    /// Configured selection deferral time in seconds (0 if not set).
    pub selection_deferral_time: u64,
}

pub(crate) enum ManagementCommand {
    GetConfig {
        reply_tx: oneshot::Sender<RouterConfig>,
    },
    EditConfig {
        new_config: RouterConfig,
        reply_tx: oneshot::Sender<Result<(), String>>,
    },
    GetOperationalState {
        reply_tx: oneshot::Sender<OperationalState>,
    },
    /// RFC 2918: trigger ROUTE-REFRESH to a capable peer from gRPC without session teardown.
    SoftReconfigIn {
        peer_addr: std::net::SocketAddr,
        reply_tx: oneshot::Sender<Result<(), String>>,
    },
    SaveConfig {
        reply_tx: oneshot::Sender<Result<(), String>>,
    },
    ShowDiff {
        reply_tx: oneshot::Sender<Result<String, String>>,
    },
    ReloadConfig {
        reply_tx: oneshot::Sender<Result<(), String>>,
    },
    /// Retrieve current BFD peer session info for CLI/gRPC observability.
    GetBfdPeers {
        reply_tx: oneshot::Sender<Vec<BfdPeerInfo>>,
    },
    /// RFC 9003: Administratively shut down a peer with an optional shutdown reason.
    ShutdownPeerWithReason {
        peer_addr: std::net::SocketAddr,
        reason: String,
        reply_tx: oneshot::Sender<Result<(), String>>,
    },
    /// Query the current RPKI connection state (show rpki).
    GetRpkiState {
        reply_tx: oneshot::Sender<crate::rpki::manager::RpkiState>,
    },
}
