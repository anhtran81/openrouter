use super::types::RouterConfig;
use anyhow::{Context, Result};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Load and validate a RouterConfig from a TOML file.
/// If the file does not exist, returns RouterConfig::default() with a warning log
/// (per user decision: "start with empty/default config if startup.toml doesn't exist").
/// Returns error for other IO failures or invalid TOML.
pub(crate) fn load_config(path: &Path) -> Result<RouterConfig> {
    match fs::read_to_string(path) {
        Ok(content) => {
            let config: RouterConfig = toml::from_str(&content)
                .with_context(|| format!("failed to parse config file {:?}", path))?;
            validate_config(&config)?;
            Ok(config)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(path = %path.display(), "startup.toml not found, starting with empty default config");
            Ok(RouterConfig::default())
        }
        Err(e) => Err(anyhow::anyhow!(e).context(format!("failed to read config file {:?}", path))),
    }
}

/// Serialize running config to TOML and write atomically to `path`.
/// Writes to `{path}.tmp` first, then renames (atomic on ext4/xfs).
pub(crate) fn save_config(config: &RouterConfig, path: &Path) -> Result<()> {
    let toml_str = toml::to_string_pretty(config).context("failed to serialize config to TOML")?;
    let tmp_path = path.with_extension("toml.tmp");
    let mut f = fs::File::create(&tmp_path)
        .with_context(|| format!("failed to create temp file {:?}", tmp_path))?;
    f.write_all(toml_str.as_bytes())
        .with_context(|| format!("failed to write temp file {:?}", tmp_path))?;
    f.sync_all()
        .with_context(|| format!("failed to sync temp file {:?}", tmp_path))?;
    fs::rename(&tmp_path, path)
        .with_context(|| format!("failed to rename {:?} to {:?}", tmp_path, path))?;
    Ok(())
}

/// Produce a unified diff between two configs (serialized as TOML).
/// Returns empty string if configs serialize identically.
pub(crate) fn config_diff(old: &RouterConfig, new: &RouterConfig) -> Result<String> {
    let old_toml = toml::to_string_pretty(old).context("serialize old config")?;
    let new_toml = toml::to_string_pretty(new).context("serialize new config")?;
    if old_toml == new_toml {
        return Ok(String::new());
    }
    Ok(unified_diff(
        &old_toml,
        &new_toml,
        "startup.toml",
        "running-config",
    ))
}

fn unified_diff(old: &str, new: &str, old_label: &str, new_label: &str) -> String {
    let diff = similar::TextDiff::from_lines(old, new);
    diff.unified_diff().header(old_label, new_label).to_string()
}

fn validate_config(config: &RouterConfig) -> Result<()> {
    use std::net::Ipv4Addr;
    if config.router_id == Ipv4Addr::new(0, 0, 0, 0) {
        anyhow::bail!("router_id must not be 0.0.0.0");
    }
    if config.local_as == 0 {
        anyhow::bail!("local_as must not be 0");
    }
    for (i, peer) in config.peers.iter().enumerate() {
        if let Some(ref pw) = peer.password {
            if pw.is_empty() {
                anyhow::bail!(
                    "peer {} ({}) has empty password — remove the field or set a non-empty value",
                    i,
                    peer.address
                );
            }
            if pw.len() > 80 {
                anyhow::bail!(
                    "peer {} ({}) password exceeds 80 bytes (TCP_MD5SIG_MAXKEYLEN limit)",
                    i,
                    peer.address
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    fn sample_config() -> RouterConfig {
        RouterConfig {
            router_id: "10.0.0.1".parse::<Ipv4Addr>().unwrap(),
            local_as: 65000,
            hold_time: 90,
            ..RouterConfig::default()
        }
    }

    #[test]
    fn load_config_reads_valid_toml_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("startup.toml");
        let toml = "router_id = \"10.0.0.1\"\nlocal_as = 65000\n";
        std::fs::write(&path, toml).unwrap();
        let config = load_config(&path).unwrap();
        assert_eq!(config.router_id, "10.0.0.1".parse::<Ipv4Addr>().unwrap());
        assert_eq!(config.local_as, 65000);
    }

    #[test]
    fn load_config_returns_default_for_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nonexistent.toml");
        let result = load_config(&path);
        assert!(
            result.is_ok(),
            "missing file should return Ok, got: {:?}",
            result.err()
        );
        let config = result.unwrap();
        assert_eq!(config.router_id, Ipv4Addr::new(0, 0, 0, 0));
        assert_eq!(config.local_as, 0);
        assert!(config.peers.is_empty());
    }

    #[test]
    fn load_config_returns_err_for_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.toml");
        // Missing router_id — should fail validate_config
        let toml = "local_as = 65000\n";
        std::fs::write(&path, toml).unwrap();
        let result = load_config(&path);
        assert!(result.is_err(), "invalid config should return Err");
    }

    #[test]
    fn save_config_writes_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("startup.toml");
        let config = sample_config();
        save_config(&config, &path).unwrap();
        // Final file should exist
        assert!(path.exists(), "startup.toml should exist after save");
        // Temp file should be gone
        let tmp = path.with_extension("toml.tmp");
        assert!(
            !tmp.exists(),
            "temp file should be removed after atomic rename"
        );
    }

    #[test]
    fn save_config_round_trips_with_load_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("startup.toml");
        let config = sample_config();
        save_config(&config, &path).unwrap();
        let loaded = load_config(&path).unwrap();
        assert_eq!(loaded.router_id, config.router_id);
        assert_eq!(loaded.local_as, config.local_as);
        assert_eq!(loaded.hold_time, config.hold_time);
    }

    #[test]
    fn config_diff_returns_empty_for_identical_configs() {
        let config = sample_config();
        let diff = config_diff(&config, &config).unwrap();
        assert!(
            diff.is_empty(),
            "diff of identical configs should be empty, got: {}",
            diff
        );
    }

    #[test]
    fn config_diff_shows_hold_time_change() {
        let old = sample_config();
        let mut new = sample_config();
        new.hold_time = 180;
        let diff = config_diff(&old, &new).unwrap();
        assert!(
            !diff.is_empty(),
            "diff should not be empty when hold_time changes"
        );
        assert!(
            diff.contains("hold_time"),
            "diff should mention hold_time, got: {}",
            diff
        );
    }

    #[test]
    fn config_diff_shows_added_peer() {
        let old = sample_config();
        let mut new = sample_config();
        new.peers.push(crate::config::types::PeerConfig {
            address: "10.0.0.2".parse::<IpAddr>().unwrap(),
            remote_as: 65001,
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
        let diff = config_diff(&old, &new).unwrap();
        assert!(
            !diff.is_empty(),
            "diff should not be empty when peer is added"
        );
        assert!(
            diff.contains("10.0.0.2") || diff.contains("peers"),
            "diff should mention added peer: {}",
            diff
        );
    }
}
