use serde::Deserialize;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Deserialize)]
pub struct RouterConfig {
    pub router_id: Ipv4Addr,
    pub local_as: u32,
    #[serde(default = "default_hold_time")]
    pub hold_time: u64, // seconds
    #[serde(default)]
    pub peers: Vec<PeerConfig>,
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
