use tokio::sync::oneshot;
use crate::config::types::RouterConfig;

/// Operational state snapshot for gRPC Get response.
#[derive(Debug, Clone, Default)]
pub struct OperationalState {
    /// (peer_addr_string, session_state_string, prefixes_received, negotiated_hold_time_secs)
    pub neighbors: Vec<(String, String, u64, u32)>,
    /// Loc-RIB entries as (prefix_string, next_hop_string, as_path_string, local_pref)
    pub loc_rib: Vec<(String, String, String, u32)>,
}

pub enum ManagementCommand {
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
}
