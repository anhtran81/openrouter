use serde::Deserialize;
use std::net::Ipv4Addr;
use ipnetwork::Ipv4Network;

#[derive(Debug, Clone, Deserialize)]
pub struct RouterConfig {
    pub router_id: Ipv4Addr,
    pub local_as: u32,
    #[serde(default = "default_hold_time")]
    pub hold_time: u64, // seconds
    #[serde(default)]
    pub peers: Vec<PeerConfig>,
    #[serde(default)]
    pub prefix_lists: Vec<PrefixList>,
    #[serde(default)]
    pub route_maps: Vec<RouteMap>,
    #[serde(default)]
    pub connected_prefixes: Vec<Ipv4Network>, // for next-hop reachability validation
    /// RFC 4456: CLUSTER_ID for this route reflector. Defaults to router_id when absent.
    #[serde(default)]
    pub cluster_id: Option<Ipv4Addr>,
    /// gRPC management server listen address. Defaults to "[::]:50051" when absent.
    #[serde(default)]
    pub management_addr: Option<String>,
    /// RFC 4271 section 9.1.2.2 step d: compare MED across routes from different ASes.
    /// Default false (only compare MED for routes from the same neighboring AS).
    #[serde(default)]
    pub always_compare_med: bool,
}

fn default_hold_time() -> u64 {
    90
}

#[derive(Debug, Clone, Deserialize)]
pub struct PeerConfig {
    pub address: Ipv4Addr,
    pub remote_as: u32,
    #[serde(default = "default_hold_time")]
    pub hold_time: u64,
    #[serde(default)]
    pub inbound_route_map: Option<String>,
    #[serde(default)]
    pub outbound_route_map: Option<String>,
    #[serde(default)]
    pub local_address: Option<Ipv4Addr>, // own interface IP for this peering link; used as NEXT_HOP for eBGP outbound
    /// RFC 4456: whether this peer is a route reflector client.
    #[serde(default)]
    pub rr_client: bool,
    /// RFC 4271 section 8.2.2 ConnectRetryTimer interval in seconds. Default 30.
    #[serde(default = "default_connect_retry_interval")]
    pub connect_retry_interval: u64,
}

fn default_connect_retry_interval() -> u64 { 30 }

// ── Policy types ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyAction {
    Permit,
    Deny,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PrefixListEntry {
    pub seq: u32,
    pub action: PolicyAction,
    pub prefix: Ipv4Network,
    pub ge: Option<u8>,
    pub le: Option<u8>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PrefixList {
    pub name: String,
    pub entries: Vec<PrefixListEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MatchClause {
    PrefixList { name: String },
    Community { value: u32 },
    AsPathContains { substring: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SetAction {
    LocalPref { value: u32 },
    NextHop { addr: Ipv4Addr },
    Med { value: u32 },
    CommunityAdd { values: Vec<u32> },
    CommunityRemove { values: Vec<u32> },
    CommunityReplace { values: Vec<u32> },
}

#[derive(Debug, Clone, Deserialize)]
pub struct RouteMapEntry {
    pub seq: u32,
    pub action: PolicyAction,
    #[serde(default)]
    pub match_clauses: Vec<MatchClause>,
    #[serde(default)]
    pub set_actions: Vec<SetAction>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RouteMap {
    pub name: String,
    pub entries: Vec<RouteMapEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── New policy config tests ──────────────────────────────────────────────

    #[test]
    fn policy_action_permit_deserializes() {
        let s = r#"action = "permit""#;
        #[derive(Deserialize)]
        struct Wrapper { action: PolicyAction }
        let w: Wrapper = toml::from_str(s).expect("should deserialize");
        assert_eq!(w.action, PolicyAction::Permit);
    }

    #[test]
    fn policy_action_deny_deserializes() {
        let s = r#"action = "deny""#;
        #[derive(Deserialize)]
        struct Wrapper { action: PolicyAction }
        let w: Wrapper = toml::from_str(s).expect("should deserialize");
        assert_eq!(w.action, PolicyAction::Deny);
    }

    #[test]
    fn router_config_prefix_lists_deserialize() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[prefix_lists]]
name = "MY-LIST"

[[prefix_lists.entries]]
seq = 10
action = "permit"
prefix = "10.0.0.0/8"
ge = 16
le = 24
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.prefix_lists.len(), 1);
        assert_eq!(config.prefix_lists[0].name, "MY-LIST");
        assert_eq!(config.prefix_lists[0].entries.len(), 1);
        assert_eq!(config.prefix_lists[0].entries[0].seq, 10);
        assert_eq!(config.prefix_lists[0].entries[0].action, PolicyAction::Permit);
        assert_eq!(config.prefix_lists[0].entries[0].ge, Some(16));
        assert_eq!(config.prefix_lists[0].entries[0].le, Some(24));
    }

    #[test]
    fn router_config_route_maps_deserialize() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[route_maps]]
name = "MY-MAP"

[[route_maps.entries]]
seq = 10
action = "permit"
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.route_maps.len(), 1);
        assert_eq!(config.route_maps[0].name, "MY-MAP");
        assert_eq!(config.route_maps[0].entries.len(), 1);
        assert_eq!(config.route_maps[0].entries[0].seq, 10);
        assert_eq!(config.route_maps[0].entries[0].action, PolicyAction::Permit);
    }

    #[test]
    fn peer_config_inbound_route_map_deserializes() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
inbound_route_map = "MY-MAP"
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.peers[0].inbound_route_map, Some("MY-MAP".to_string()));
    }

    #[test]
    fn peer_config_outbound_route_map_deserializes() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
outbound_route_map = "OUT-MAP"
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.peers[0].outbound_route_map, Some("OUT-MAP".to_string()));
    }

    #[test]
    fn router_config_without_policy_fields_deserializes_backward_compat() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize without policy fields");
        assert!(config.prefix_lists.is_empty());
        assert!(config.route_maps.is_empty());
    }

    #[test]
    fn local_address_field_deserializes_from_toml() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
local_address = "10.0.0.6"
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(
            config.peers[0].local_address,
            Some("10.0.0.6".parse::<Ipv4Addr>().unwrap())
        );
    }

    #[test]
    fn local_address_absent_deserializes_to_none() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.peers[0].local_address, None);
    }

    #[test]
    fn peer_config_without_policy_fields_deserializes_backward_compat() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize without policy fields");
        assert_eq!(config.peers[0].inbound_route_map, None);
        assert_eq!(config.peers[0].outbound_route_map, None);
    }

    // ── RR config tests ──────────────────────────────────────────────────────

    #[test]
    fn connect_retry_interval_defaults_to_30() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].connect_retry_interval, 30);
    }

    #[test]
    fn connect_retry_interval_deserializes_custom() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nconnect_retry_interval=10";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].connect_retry_interval, 10);
    }

    #[test]
    fn rr_client_defaults_to_false() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(!c.peers[0].rr_client);
    }

    #[test]
    fn rr_client_deserializes_true() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nrr_client=true";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(c.peers[0].rr_client);
    }

    #[test]
    fn cluster_id_defaults_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(c.cluster_id.is_none());
    }

    #[test]
    fn cluster_id_deserializes() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\ncluster_id=\"10.0.0.5\"";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.cluster_id, Some("10.0.0.5".parse().unwrap()));
    }

    // ── management_addr tests ────────────────────────────────────────────────

    #[test]
    fn always_compare_med_defaults_to_false() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(!c.always_compare_med);
    }

    #[test]
    fn always_compare_med_deserializes_true() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\nalways_compare_med=true";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(c.always_compare_med);
    }

    #[test]
    fn management_addr_absent_deserializes_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(c.management_addr.is_none());
    }

    #[test]
    fn management_addr_deserializes() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\nmanagement_addr=\"0.0.0.0:50051\"";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.management_addr, Some("0.0.0.0:50051".to_string()));
    }

    // ── Existing tests ───────────────────────────────────────────────────────

    #[test]
    fn router_config_deserializes_from_toml() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.router_id, "10.0.0.1".parse::<Ipv4Addr>().unwrap());
        assert_eq!(config.local_as, 65000);
        assert_eq!(config.hold_time, 90); // default
        assert!(config.peers.is_empty());
    }

    #[test]
    fn peer_config_deserializes_with_all_fields() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
hold_time = 30
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.peers.len(), 1);
        let peer = &config.peers[0];
        assert_eq!(peer.address, "10.0.0.2".parse::<Ipv4Addr>().unwrap());
        assert_eq!(peer.remote_as, 65001);
        assert_eq!(peer.hold_time, 30);
    }
}
