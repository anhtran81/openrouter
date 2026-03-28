use crate::rpki::types::RpkiPolicy;
use ipnetwork::Ipv4Network;
use ipnetwork::Ipv6Network;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::net::Ipv6Addr;
use std::net::{IpAddr, Ipv4Addr};

/// RFC 9234 §2 — BGP Role values for route leak prevention.
/// Used in the BGP Role capability (code 9) and OTC attribute enforcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BgpRole {
    Provider = 0,
    Rs = 1,
    #[serde(rename = "rs_client")]
    RsClient = 2,
    Customer = 3,
    Peer = 4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RouterConfig {
    pub router_id: Ipv4Addr,
    pub local_as: u32,
    #[serde(default = "default_hold_time")]
    pub hold_time: u64, // seconds
    #[serde(default)]
    pub peers: Vec<PeerConfig>,
    #[serde(default)]
    pub prefix_lists: Vec<PrefixList>,
    #[serde(default)]
    pub prefix_lists_v6: Vec<PrefixListV6>,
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
    /// RFC 4724: restart_time advertised in GR capability OPEN. None = use default (120s).
    #[serde(default)]
    pub restart_time: Option<u16>,
    /// RFC 4724 §4.1: selection_deferral_time for the restarting speaker.
    /// None = use default (360 seconds). Configurable via TOML.
    #[serde(default)]
    pub selection_deferral_time: Option<u64>,
    /// Set programmatically at startup: true if this is a graceful restart (state file found).
    /// Not read from TOML.
    #[serde(skip)]
    pub is_restarting: bool,
    /// RFC 8210: RTR cache address ("host:port") for RPKI validation. None = RPKI disabled.
    #[serde(default)]
    pub rpki_cache: Option<String>,
}

fn default_hold_time() -> u64 {
    90
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self {
            router_id: std::net::Ipv4Addr::new(0, 0, 0, 0),
            local_as: 0,
            hold_time: 90,
            peers: Vec::new(),
            prefix_lists: Vec::new(),
            prefix_lists_v6: Vec::new(),
            route_maps: Vec::new(),
            connected_prefixes: Vec::new(),
            cluster_id: None,
            management_addr: None,
            always_compare_med: false,
            restart_time: None,
            selection_deferral_time: None,
            is_restarting: false,
            rpki_cache: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PeerConfig {
    pub address: IpAddr,
    pub remote_as: u32,
    #[serde(default = "default_hold_time")]
    pub hold_time: u64,
    #[serde(default)]
    pub inbound_route_map: Option<String>,
    #[serde(default)]
    pub outbound_route_map: Option<String>,
    #[serde(default)]
    pub local_address: Option<IpAddr>, // own interface IP for this peering link; used as NEXT_HOP for eBGP outbound
    /// RFC 4456: whether this peer is a route reflector client.
    #[serde(default)]
    pub rr_client: bool,
    /// RFC 4271 section 8.2.2 ConnectRetryTimer interval in seconds. Default 30.
    #[serde(default = "default_connect_retry_interval")]
    pub connect_retry_interval: u64,
    /// MRAI in seconds (RFC 4271 SS9.2.1.1). None = RFC default (30s eBGP, 5s iBGP).
    #[serde(default)]
    pub mrai_interval: Option<u64>,
    /// TCP-MD5 password (RFC 2385). None = no authentication.
    /// Validated at config load: non-empty, max 80 bytes (TCP_MD5SIG_MAXKEYLEN limit).
    #[serde(default)]
    pub password: Option<String>,
    /// RFC 4724: per-peer stalepath retention time in seconds. None = use router default.
    #[serde(default)]
    pub stalepath_time: Option<u64>,
    /// Enable IPv6 unicast MP-BGP capability (AFI=2, SAFI=1) for this peer.
    /// When true, OPEN messages include MultiprotocolExtensions and GR AFI tuples for IPv6.
    /// Default false — IPv4-only unless explicitly enabled.
    #[serde(default)]
    pub enable_ipv6: bool,
    /// Interface index for IPv6 link-local next-hop FIB installation (RTA_OIF).
    /// Required when peer uses link-local next-hop (fe80::/10). If absent, link-local
    /// routes are excluded from FIB with a warning log.
    #[serde(default)]
    pub interface_index: Option<u32>,
    /// Administrative shutdown. When true, the router sends NOTIFICATION Cease and tears down the session.
    #[serde(default)]
    pub admin_down: bool,
    /// Enable BFD liveness detection for this peer (RFC 5880).
    /// When true, the router creates a BFD session to monitor link liveness.
    #[serde(default)]
    pub bfd: bool,
    /// GTSM TTL security (RFC 5082). When true, sets IP_TTL=255 outbound and
    /// IP_MINTTL=255 inbound on TCP sockets for this peer. IPv6 peers use
    /// IPV6_MINHOPCOUNT=255 instead. Default false.
    #[serde(default)]
    pub ttl_security: bool,
    /// RFC 9234 BGP Role for this peer session. None = no role capability advertised.
    #[serde(default)]
    pub bgp_role: Option<BgpRole>,
    /// RFC 9234 strict mode. When true, session is torn down on role mismatch.
    /// Requires bgp_role to be set. Default false.
    #[serde(default)]
    pub strict_mode: bool,
    /// RFC 6811 RPKI policy for this peer. None = prefer-valid tiebreaker only (default).
    #[serde(default)]
    pub rpki_policy: Option<RpkiPolicy>,
    /// RFC 7911 Add-Path: advertise send capability for this peer.
    /// When true, we may send multiple paths per prefix to this peer.
    #[serde(default)]
    pub add_path_send: bool,
    /// RFC 7911 Add-Path: advertise receive capability for this peer.
    /// When true, we accept multiple paths per prefix from this peer.
    #[serde(default)]
    pub add_path_receive: bool,
}

fn default_connect_retry_interval() -> u64 {
    30
}

// ── Extended Community hex newtype ────────────────────────────────────────────

/// TOML deserialization wrapper for an 8-byte Extended Community value.
/// Accepts a 16-character hex string (e.g. `"00020000fde80064"`) and decodes to `[u8; 8]`.
#[derive(Debug, Clone)]
pub(crate) struct ExtCommunityHex(pub [u8; 8]);

impl Serialize for ExtCommunityHex {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let hex: String = self.0.iter().map(|b| format!("{:02x}", b)).collect();
        serializer.serialize_str(&hex)
    }
}

struct ExtCommunityHexVisitor;

impl<'de> Visitor<'de> for ExtCommunityHexVisitor {
    type Value = ExtCommunityHex;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a 16-character hex string representing 8 bytes")
    }

    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        if v.len() != 16 {
            return Err(E::custom(format!("expected 16 hex chars, got {}", v.len())));
        }
        let mut bytes = [0u8; 8];
        for (i, byte) in bytes.iter_mut().enumerate() {
            let chunk = &v[i * 2..i * 2 + 2];
            *byte = u8::from_str_radix(chunk, 16)
                .map_err(|_| E::custom(format!("invalid hex byte '{}'", chunk)))?;
        }
        Ok(ExtCommunityHex(bytes))
    }
}

impl<'de> Deserialize<'de> for ExtCommunityHex {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_str(ExtCommunityHexVisitor)
    }
}

// ── Large Community config struct ─────────────────────────────────────────────

/// TOML deserialization struct for a Large Community value (RFC 8092).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LargeCommunityConfig {
    pub global_admin: u32,
    pub local_data_1: u32,
    pub local_data_2: u32,
}

// ── Policy types ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PolicyAction {
    Permit,
    Deny,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PrefixListEntry {
    pub seq: u32,
    pub action: PolicyAction,
    pub prefix: Ipv4Network,
    pub ge: Option<u8>,
    pub le: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct PrefixList {
    pub name: String,
    pub entries: Vec<PrefixListEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PrefixListEntryV6 {
    pub seq: u32,
    pub action: PolicyAction,
    pub prefix: Ipv6Network,
    pub ge: Option<u8>,
    pub le: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct PrefixListV6 {
    pub name: String,
    pub entries: Vec<PrefixListEntryV6>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum MatchClause {
    PrefixList {
        name: String,
    },
    Community {
        value: u32,
    },
    AsPathContains {
        substring: String,
    },
    /// Match on Extended Community type and subtype bytes (RFC 4360).
    ExtCommunity {
        type_byte: u8,
        subtype_byte: u8,
    },
    /// Match on Large Community global_admin and optional local_data fields (RFC 8092).
    LargeCommunity {
        global_admin: u32,
        local_data_1: Option<u32>,
        local_data_2: Option<u32>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum SetAction {
    LocalPref {
        value: u32,
    },
    NextHop {
        addr: Ipv4Addr,
    },
    NextHopV6 {
        addr: Ipv6Addr,
    },
    Med {
        value: u32,
    },
    CommunityAdd {
        values: Vec<u32>,
    },
    CommunityRemove {
        values: Vec<u32>,
    },
    CommunityReplace {
        values: Vec<u32>,
    },
    /// Replace entire Extended Community attribute with given values.
    ExtCommunityReplace {
        values: Vec<ExtCommunityHex>,
    },
    /// Add values to the Extended Community attribute (no duplicates).
    ExtCommunityAdd {
        values: Vec<ExtCommunityHex>,
    },
    /// Replace entire Large Community attribute with given values.
    LargeCommunityReplace {
        values: Vec<LargeCommunityConfig>,
    },
    /// Add values to the Large Community attribute (no duplicates).
    LargeCommunityAdd {
        values: Vec<LargeCommunityConfig>,
    },
    /// Remove matching entries from the Large Community attribute.
    LargeCommunityRemove {
        values: Vec<LargeCommunityConfig>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RouteMapEntry {
    pub seq: u32,
    pub action: PolicyAction,
    #[serde(default)]
    pub match_clauses: Vec<MatchClause>,
    #[serde(default)]
    pub set_actions: Vec<SetAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct RouteMap {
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
        struct Wrapper {
            action: PolicyAction,
        }
        let w: Wrapper = toml::from_str(s).expect("should deserialize");
        assert_eq!(w.action, PolicyAction::Permit);
    }

    #[test]
    fn policy_action_deny_deserializes() {
        let s = r#"action = "deny""#;
        #[derive(Deserialize)]
        struct Wrapper {
            action: PolicyAction,
        }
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
        assert_eq!(
            config.prefix_lists[0].entries[0].action,
            PolicyAction::Permit
        );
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
        assert_eq!(
            config.peers[0].inbound_route_map,
            Some("MY-MAP".to_string())
        );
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
        assert_eq!(
            config.peers[0].outbound_route_map,
            Some("OUT-MAP".to_string())
        );
    }

    #[test]
    fn router_config_without_policy_fields_deserializes_backward_compat() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000
"#;
        let config: RouterConfig =
            toml::from_str(toml_str).expect("should deserialize without policy fields");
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
            Some("10.0.0.6".parse::<IpAddr>().unwrap())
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
        let config: RouterConfig =
            toml::from_str(toml_str).expect("should deserialize without policy fields");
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
    fn mrai_interval_absent_deserializes_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].mrai_interval, None);
    }

    #[test]
    fn mrai_interval_deserializes_custom_value() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nmrai_interval=10";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].mrai_interval, Some(10));
    }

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

    // ── TCP-MD5 password config tests ────────────────────────────────────────

    /// Helper that applies the same validation logic as main.rs to a PeerConfig password.
    fn validate_peer_password(pw: &str) -> Result<(), String> {
        if pw.is_empty() {
            return Err("empty password".to_string());
        }
        if pw.len() > 80 {
            return Err("password exceeds 80 bytes".to_string());
        }
        Ok(())
    }

    #[test]
    fn password_validation_rejects_empty() {
        assert!(validate_peer_password("").is_err());
    }

    #[test]
    fn password_validation_rejects_oversized() {
        // 81-byte password (a * 81) must be rejected
        let pw = "a".repeat(81);
        assert!(validate_peer_password(&pw).is_err());
    }

    #[test]
    fn password_validation_accepts_max_length() {
        // Exactly 80 bytes must succeed
        let pw = "a".repeat(80);
        assert!(validate_peer_password(&pw).is_ok());
    }

    #[test]
    fn peer_password_field_deserializes() {
        let toml = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
password = "secret"
"#;
        let config: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.peers[0].password, Some("secret".to_string()));
    }

    #[test]
    fn peer_password_absent_is_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let config: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.peers[0].password, None);
    }

    // ── GR restarting speaker config tests ───────────────────────────────────

    #[test]
    fn test_selection_deferral_time_config() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\nselection_deferral_time=120";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.selection_deferral_time, Some(120));
    }

    #[test]
    fn test_selection_deferral_time_absent_defaults_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.selection_deferral_time, None);
    }

    // ── GR config tests ──────────────────────────────────────────────────────

    #[test]
    fn test_stalepath_time_config() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nstalepath_time=10";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].stalepath_time, Some(10));
    }

    #[test]
    fn test_stalepath_time_absent_defaults_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].stalepath_time, None);
    }

    #[test]
    fn test_restart_time_config() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\nrestart_time=90";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.restart_time, Some(90));
    }

    #[test]
    fn test_restart_time_absent_defaults_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.restart_time, None);
    }

    // ── IPv6 prefix list config type tests ──────────────────────────────────

    #[test]
    fn prefix_list_v6_deserializes_from_toml() {
        let toml_str = r#"
seq = 10
action = "permit"
prefix = "2001:db8::/32"
ge = 32
le = 48
"#;
        #[derive(serde::Deserialize)]
        struct Wrapper {
            seq: u32,
            action: PolicyAction,
            prefix: Ipv6Network,
            ge: Option<u8>,
            le: Option<u8>,
        }
        let w: Wrapper =
            toml::from_str(toml_str).expect("should deserialize PrefixListEntryV6 fields");
        assert_eq!(w.seq, 10);
        assert_eq!(w.action, PolicyAction::Permit);
        assert_eq!(w.prefix, "2001:db8::/32".parse::<Ipv6Network>().unwrap());
        assert_eq!(w.ge, Some(32));
        assert_eq!(w.le, Some(48));
    }

    #[test]
    fn router_config_prefix_lists_v6_default_empty() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000
"#;
        let config: RouterConfig =
            toml::from_str(toml_str).expect("should deserialize without prefix_lists_v6");
        assert!(config.prefix_lists_v6.is_empty());
    }

    #[test]
    fn router_config_prefix_lists_v6_deserializes() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[prefix_lists_v6]]
name = "V6-LIST"

[[prefix_lists_v6.entries]]
seq = 10
action = "permit"
prefix = "2001:db8::/32"
ge = 32
le = 48
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(config.prefix_lists_v6.len(), 1);
        assert_eq!(config.prefix_lists_v6[0].name, "V6-LIST");
        assert_eq!(config.prefix_lists_v6[0].entries.len(), 1);
        assert_eq!(config.prefix_lists_v6[0].entries[0].seq, 10);
        assert_eq!(
            config.prefix_lists_v6[0].entries[0].action,
            PolicyAction::Permit
        );
        assert_eq!(config.prefix_lists_v6[0].entries[0].ge, Some(32));
        assert_eq!(config.prefix_lists_v6[0].entries[0].le, Some(48));
    }

    #[test]
    fn set_action_next_hop_v6_deserializes() {
        let toml_str = r#"type = "next_hop_v6"
addr = "2001:db8::1"
"#;
        let action: SetAction =
            toml::from_str(toml_str).expect("should deserialize SetAction::NextHopV6");
        match action {
            SetAction::NextHopV6 { addr } => {
                assert_eq!(addr, "2001:db8::1".parse::<Ipv6Addr>().unwrap());
            }
            _ => panic!("unexpected variant"),
        }
    }

    // ── BGP Role config tests (RFC 9234) ─────────────────────────────────────

    #[test]
    fn bgp_role_defaults_to_none() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].bgp_role, None, "bgp_role should default to None");
    }

    #[test]
    fn strict_mode_defaults_to_false() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(
            !c.peers[0].strict_mode,
            "strict_mode should default to false"
        );
    }

    #[test]
    fn bgp_role_customer_deserializes() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nbgp_role=\"customer\"";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].bgp_role, Some(BgpRole::Customer));
    }

    #[test]
    fn bgp_role_provider_deserializes() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nbgp_role=\"provider\"";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].bgp_role, Some(BgpRole::Provider));
    }

    #[test]
    fn bgp_role_rs_client_deserializes() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nbgp_role=\"rs_client\"";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert_eq!(c.peers[0].bgp_role, Some(BgpRole::RsClient));
    }

    #[test]
    fn strict_mode_true_deserializes() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nstrict_mode=true";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(c.peers[0].strict_mode, "strict_mode should be true");
    }

    // ── GTSM ttl_security config tests ──────────────────────────────────────

    #[test]
    fn ttl_security_defaults_to_false() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(
            !c.peers[0].ttl_security,
            "ttl_security should default to false"
        );
    }

    #[test]
    fn ttl_security_deserializes_true() {
        let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001\nttl_security=true";
        let c: RouterConfig = toml::from_str(toml).unwrap();
        assert!(c.peers[0].ttl_security, "ttl_security should be true");
    }

    #[test]
    fn ttl_security_round_trips_through_toml() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
ttl_security = true
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        assert!(config.peers[0].ttl_security);
        let serialized = toml::to_string_pretty(&config).expect("should serialize");
        let config2: RouterConfig = toml::from_str(&serialized).expect("round-trip deserialize");
        assert!(
            config2.peers[0].ttl_security,
            "ttl_security should survive round-trip"
        );
    }

    // ── IpAddr dual-stack PeerConfig tests ──────────────────────────────────

    #[test]
    fn test_peer_config_ipv4_backward_compat() {
        let toml_str = r#"
            address = "10.0.0.1"
            remote_as = 65001
        "#;
        let config: PeerConfig = toml::from_str(toml_str).unwrap();
        assert!(config.address.is_ipv4());
    }

    #[test]
    fn test_peer_config_ipv6_address() {
        let toml_str = r#"
            address = "2001:db8:1::2"
            remote_as = 65006
            enable_ipv6 = true
        "#;
        let config: PeerConfig = toml::from_str(toml_str).unwrap();
        assert!(config.address.is_ipv6());
    }

    // ── Serialize round-trip tests ───────────────────────────────────────────

    #[test]
    fn router_config_round_trips_through_toml() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000
hold_time = 90

[[peers]]
address = "10.0.0.2"
remote_as = 65001
hold_time = 90
connect_retry_interval = 30
rr_client = false
always_compare_med = false
enable_ipv6 = false
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        let serialized = toml::to_string_pretty(&config).expect("should serialize");
        let config2: RouterConfig =
            toml::from_str(&serialized).expect("should deserialize after round-trip");
        assert_eq!(config.router_id, config2.router_id);
        assert_eq!(config.local_as, config2.local_as);
        assert_eq!(config.hold_time, config2.hold_time);
        assert_eq!(config.peers.len(), config2.peers.len());
        assert_eq!(config.peers[0].address, config2.peers[0].address);
        assert_eq!(config.peers[0].remote_as, config2.peers[0].remote_as);
    }

    #[test]
    fn ext_community_hex_serialize_produces_hex_string() {
        let ec = ExtCommunityHex([0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]);
        #[derive(Serialize, Deserialize)]
        struct Wrapper {
            value: ExtCommunityHex,
        }
        let w = Wrapper { value: ec };
        let serialized = toml::to_string_pretty(&w).expect("should serialize");
        assert!(
            serialized.contains("00020000fde80064"),
            "got: {}",
            serialized
        );
        let w2: Wrapper = toml::from_str(&serialized).expect("should deserialize after round-trip");
        assert_eq!(w2.value.0, [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]);
    }

    #[test]
    fn peer_config_with_optional_fields_round_trips() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
password = "secret"
enable_ipv6 = true
inbound_route_map = "MY-MAP"
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        let serialized = toml::to_string_pretty(&config).expect("should serialize");
        let config2: RouterConfig = toml::from_str(&serialized).expect("round-trip deserialize");
        assert_eq!(config2.peers[0].password, Some("secret".to_string()));
        assert!(config2.peers[0].enable_ipv6);
        assert_eq!(
            config2.peers[0].inbound_route_map,
            Some("MY-MAP".to_string())
        );
    }

    #[test]
    fn route_map_with_ext_community_round_trips() {
        let toml_str = r#"
router_id = "10.0.0.1"
local_as = 65000

[[route_maps]]
name = "EXT-MAP"

[[route_maps.entries]]
seq = 10
action = "permit"

[[route_maps.entries.match_clauses]]
type = "ext_community"
type_byte = 0
subtype_byte = 2

[[route_maps.entries.set_actions]]
type = "ext_community_replace"
values = ["00020000fde80064"]
"#;
        let config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        let serialized = toml::to_string_pretty(&config).expect("should serialize");
        let config2: RouterConfig = toml::from_str(&serialized).expect("round-trip deserialize");
        assert_eq!(config2.route_maps[0].name, "EXT-MAP");
        assert_eq!(config2.route_maps[0].entries[0].seq, 10);
        match &config2.route_maps[0].entries[0].set_actions[0] {
            SetAction::ExtCommunityReplace { values } => {
                assert_eq!(
                    values[0].0,
                    [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]
                );
            }
            _ => panic!("unexpected SetAction variant"),
        }
    }

    #[test]
    fn is_restarting_not_in_serialized_output() {
        let toml_str = "router_id = \"10.0.0.1\"\nlocal_as = 65000";
        let mut config: RouterConfig = toml::from_str(toml_str).expect("should deserialize");
        config.is_restarting = true;
        let serialized = toml::to_string_pretty(&config).expect("should serialize");
        assert!(
            !serialized.contains("is_restarting"),
            "is_restarting should not appear in serialized output: {}",
            serialized
        );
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
        assert_eq!(peer.address, "10.0.0.2".parse::<IpAddr>().unwrap());
        assert_eq!(peer.remote_as, 65001);
        assert_eq!(peer.hold_time, 30);
    }

    // ── ExtCommunity / LargeCommunity config type tests ──────────────────────

    #[test]
    fn ext_community_hex_parses_16_char_hex() {
        // "00020000fde80064" = [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]
        let toml = r#"value = "00020000fde80064""#;
        #[derive(Deserialize)]
        struct Wrapper {
            value: ExtCommunityHex,
        }
        let w: Wrapper = toml::from_str(toml).expect("should deserialize");
        assert_eq!(w.value.0, [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]);
    }

    #[test]
    fn ext_community_hex_wrong_length_returns_error() {
        // 14 chars — should fail
        let toml = r#"value = "00020000fde800""#;
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct Wrapper {
            value: ExtCommunityHex,
        }
        let result = toml::from_str::<Wrapper>(toml);
        assert!(result.is_err(), "should fail with wrong length");
    }

    #[test]
    fn match_clause_ext_community_deserializes() {
        let toml = r#"type = "ext_community"
type_byte = 0
subtype_byte = 2
"#;
        let clause: MatchClause = toml::from_str(toml).expect("should deserialize");
        match clause {
            MatchClause::ExtCommunity {
                type_byte,
                subtype_byte,
            } => {
                assert_eq!(type_byte, 0);
                assert_eq!(subtype_byte, 2);
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn match_clause_large_community_deserializes_with_optional_fields() {
        let toml = r#"type = "large_community"
global_admin = 65000
"#;
        let clause: MatchClause = toml::from_str(toml).expect("should deserialize");
        match clause {
            MatchClause::LargeCommunity {
                global_admin,
                local_data_1,
                local_data_2,
            } => {
                assert_eq!(global_admin, 65000);
                assert_eq!(local_data_1, None);
                assert_eq!(local_data_2, None);
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn set_action_ext_community_add_deserializes() {
        let toml = r#"type = "ext_community_add"
values = ["00020000fde80064"]
"#;
        let action: SetAction = toml::from_str(toml).expect("should deserialize");
        match action {
            SetAction::ExtCommunityAdd { values } => {
                assert_eq!(values.len(), 1);
                assert_eq!(
                    values[0].0,
                    [0x00, 0x02, 0x00, 0x00, 0xfd, 0xe8, 0x00, 0x64]
                );
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn set_action_large_community_add_deserializes() {
        let toml = r#"type = "large_community_add"

[[values]]
global_admin = 65000
local_data_1 = 100
local_data_2 = 200
"#;
        let action: SetAction = toml::from_str(toml).expect("should deserialize");
        match action {
            SetAction::LargeCommunityAdd { values } => {
                assert_eq!(values.len(), 1);
                assert_eq!(values[0].global_admin, 65000);
                assert_eq!(values[0].local_data_1, 100);
                assert_eq!(values[0].local_data_2, 200);
            }
            _ => panic!("unexpected variant"),
        }
    }
}
