use openrouter::management::server::openrouter_v1::{
    management_service_client::ManagementServiceClient, ClearPeerRequest, EditConfigRequest,
    GetBfdPeersRequest, GetConfigRequest, GetRequest, RouterConfigProto, SaveConfigRequest,
    ShowDiffRequest,
};
use std::collections::HashMap;
use tonic::transport::Channel;

use super::display;
use super::prompt::CliMode;

/// Dispatch a command line to the appropriate gRPC call and display formatter.
///
/// Returns the string to print, or an error message prefixed with '%'.
/// Mode transitions (configure terminal, exit) update `mode` in place.
pub async fn dispatch_command(
    client: &mut ManagementServiceClient<Channel>,
    mode: &mut CliMode,
    line: &str,
) -> anyhow::Result<String> {
    let line = line.trim();

    // Handle '?' help suffix — return help text without dispatching
    if line.ends_with('?') {
        let prefix = line.trim_end_matches('?').trim();
        let tokens: Vec<&str> = if prefix.is_empty() {
            vec![]
        } else {
            prefix.split_whitespace().collect()
        };
        return Ok(help_for_context(&tokens, *mode));
    }

    let tokens: Vec<&str> = line.split_whitespace().collect();

    match *mode {
        CliMode::Exec => dispatch_exec(client, mode, &tokens, line).await,
        CliMode::Config => dispatch_config(client, mode, &tokens, line).await,
    }
}

// ── Exec mode ─────────────────────────────────────────────────────────────────

async fn dispatch_exec(
    client: &mut ManagementServiceClient<Channel>,
    mode: &mut CliMode,
    tokens: &[&str],
    line: &str,
) -> anyhow::Result<String> {
    match tokens {
        ["show", "bgp", "summary"] => {
            let state = client
                .get(GetRequest {})
                .await?
                .into_inner()
                .state
                .unwrap_or_default();
            let config = client
                .get_config(GetConfigRequest {})
                .await?
                .into_inner()
                .config
                .unwrap_or_default();
            let peer_as_map = build_peer_as_map(&config);
            Ok(display::format_bgp_summary(&state.neighbors, &peer_as_map))
        }
        ["show", "bgp", "neighbors", addr] => {
            let state = client
                .get(GetRequest {})
                .await?
                .into_inner()
                .state
                .unwrap_or_default();
            let config = client
                .get_config(GetConfigRequest {})
                .await?
                .into_inner()
                .config
                .unwrap_or_default();
            let peer_as_map = build_peer_as_map(&config);
            Ok(display::format_neighbor_detail(
                &state.neighbors,
                addr,
                &peer_as_map,
            ))
        }
        ["show", "bgp", "neighbors"] => {
            Err(anyhow::anyhow!("% Usage: show bgp neighbors <address>"))
        }
        ["show", "ip", "route"] => {
            let state = client
                .get(GetRequest {})
                .await?
                .into_inner()
                .state
                .unwrap_or_default();
            Ok(display::format_rib_table(&state.loc_rib, false))
        }
        ["show", "ipv6", "route"] => {
            let state = client
                .get(GetRequest {})
                .await?
                .into_inner()
                .state
                .unwrap_or_default();
            Ok(display::format_rib_table(&state.loc_rib, true))
        }
        ["show", "running-config"] => {
            let config = client
                .get_config(GetConfigRequest {})
                .await?
                .into_inner()
                .config
                .unwrap_or_default();
            Ok(display::format_running_config(&config))
        }
        ["show", "diff"] => {
            let resp = client.show_diff(ShowDiffRequest {}).await?.into_inner();
            if !resp.error.is_empty() {
                return Err(anyhow::anyhow!("{}", resp.error));
            }
            if resp.diff.is_empty() {
                Ok("% No differences\n".to_string())
            } else {
                Ok(resp.diff)
            }
        }
        ["show", "bfd", "peers"] => {
            let resp = client
                .get_bfd_peers(GetBfdPeersRequest {})
                .await?
                .into_inner();
            Ok(display::format_bfd_peers(&resp.peers))
        }
        ["write"] | ["save"] => {
            let resp = client.save_config(SaveConfigRequest {}).await?.into_inner();
            if resp.success {
                Ok("Configuration saved.\n".to_string())
            } else {
                Err(anyhow::anyhow!("% Save failed: {}", resp.error))
            }
        }
        ["clear", "bgp", "peer", addr, "shutdown", "reason", rest @ ..] if !rest.is_empty() => {
            let reason = rest.join(" ").trim_matches('"').to_string();
            let peer_str = if addr.contains(':') {
                addr.to_string()
            } else {
                format!("{addr}:179")
            };
            let resp = client
                .clear_peer(ClearPeerRequest {
                    peer_address: peer_str,
                    shutdown_reason: reason,
                })
                .await?
                .into_inner();
            if resp.success {
                Ok(format!("Peer {} shutdown with reason sent.\n", addr))
            } else {
                Err(anyhow::anyhow!("% {}", resp.error))
            }
        }
        ["clear", "bgp", "peer", addr, "shutdown"] => {
            let peer_str = if addr.contains(':') {
                addr.to_string()
            } else {
                format!("{addr}:179")
            };
            let resp = client
                .clear_peer(ClearPeerRequest {
                    peer_address: peer_str,
                    shutdown_reason: String::new(),
                })
                .await?
                .into_inner();
            if resp.success {
                Ok(format!("Peer {} shutdown sent.\n", addr))
            } else {
                Err(anyhow::anyhow!("% {}", resp.error))
            }
        }
        ["configure", "terminal"] | ["conf", "t"] => {
            *mode = CliMode::Config;
            Ok("Entering configuration mode.\n".to_string())
        }
        ["exit"] | ["quit"] => {
            // Signals REPL exit — handled in main.rs; dispatch returns empty
            Ok(String::new())
        }
        _ => Err(anyhow::anyhow!("% Unknown command: {}", line)),
    }
}

// ── Config mode ────────────────────────────────────────────────────────────────

async fn dispatch_config(
    client: &mut ManagementServiceClient<Channel>,
    mode: &mut CliMode,
    tokens: &[&str],
    line: &str,
) -> anyhow::Result<String> {
    match tokens {
        ["neighbor", addr, "shutdown"] => {
            let mut config = client
                .get_config(GetConfigRequest {})
                .await?
                .into_inner()
                .config
                .unwrap_or_default();
            match config.peers.iter_mut().find(|p| p.address == *addr) {
                Some(peer) => {
                    peer.admin_down = true;
                    client
                        .edit_config(EditConfigRequest {
                            config: Some(config),
                        })
                        .await?;
                    Ok(format!("% Neighbor {} administratively shut down\n", addr))
                }
                None => Err(anyhow::anyhow!(
                    "% Neighbor {} not found in configuration",
                    addr
                )),
            }
        }
        ["no", "neighbor", addr, "shutdown"] => {
            let mut config = client
                .get_config(GetConfigRequest {})
                .await?
                .into_inner()
                .config
                .unwrap_or_default();
            match config.peers.iter_mut().find(|p| p.address == *addr) {
                Some(peer) => {
                    peer.admin_down = false;
                    client
                        .edit_config(EditConfigRequest {
                            config: Some(config),
                        })
                        .await?;
                    Ok(format!("% Neighbor {} enabled\n", addr))
                }
                None => Err(anyhow::anyhow!(
                    "% Neighbor {} not found in configuration",
                    addr
                )),
            }
        }
        ["exit"] | ["quit"] => {
            *mode = CliMode::Exec;
            Ok(String::new())
        }
        _ => Err(anyhow::anyhow!("% Unknown config command: {}", line)),
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Build a map of peer address -> remote AS from a router config.
pub fn build_peer_as_map(config: &RouterConfigProto) -> HashMap<String, u32> {
    config
        .peers
        .iter()
        .map(|p| (p.address.clone(), p.remote_as))
        .collect()
}

/// Return help text listing available subcommands for the given token context and mode.
///
/// Format: two columns — command name (left-aligned 20 chars) and description.
pub fn help_for_context(tokens: &[&str], mode: CliMode) -> String {
    let entries: &[(&str, &str)] = match mode {
        CliMode::Exec => match tokens {
            [] => &[
                ("show", "Display system information"),
                (
                    "clear",
                    "Clear BGP peer sessions (RFC 9003 shutdown communication)",
                ),
                ("configure", "Enter configuration mode (configure terminal)"),
                ("write", "Save running config to disk"),
                ("exit", "Exit the CLI"),
            ],
            ["show"] => &[
                ("bgp", "BGP protocol information"),
                ("ip", "IPv4 routing information"),
                ("ipv6", "IPv6 routing information"),
                ("running-config", "Current running configuration"),
                ("bfd", "BFD peer information"),
                ("diff", "Diff between running and startup config"),
            ],
            ["show", "bgp"] => &[
                ("summary", "BGP neighbor summary table"),
                ("neighbors", "Detailed BGP neighbor information"),
            ],
            ["show", "bgp", "neighbors"] => &[("<address>", "IP address of the neighbor")],
            ["show", "ip"] => &[("route", "IPv4 routing table")],
            ["show", "ipv6"] => &[("route", "IPv6 routing table")],
            ["show", "bfd"] => &[("peers", "BFD peer sessions")],
            ["clear"] => &[("bgp", "BGP operations")],
            ["clear", "bgp"] => &[("peer", "Clear a BGP peer session")],
            ["clear", "bgp", "peer"] => &[("<address>", "IP address of the peer")],
            ["clear", "bgp", "peer", _] => &[("shutdown", "Send Cease NOTIFICATION to peer")],
            ["clear", "bgp", "peer", _, "shutdown"] => &[
                ("reason", "Include RFC 9003 shutdown reason"),
                ("<enter>", "Send Cease without reason"),
            ],
            ["clear", "bgp", "peer", _, "shutdown", "reason"] => {
                &[("<text>", "Shutdown reason (e.g. \"maintenance window\")")]
            }
            _ => &[],
        },
        CliMode::Config => match tokens {
            [] => &[
                ("neighbor", "Configure a BGP neighbor"),
                ("no", "Negate a command"),
                ("exit", "Exit configuration mode"),
            ],
            ["neighbor"] => &[("<address>", "IP address of the neighbor")],
            ["neighbor", _] => &[("shutdown", "Administratively shut down the neighbor")],
            ["no"] => &[("neighbor", "Remove a neighbor configuration")],
            ["no", "neighbor"] => &[("<address>", "IP address of the neighbor")],
            ["no", "neighbor", _] => &[("shutdown", "Re-enable a shut-down neighbor")],
            _ => &[],
        },
    };

    if entries.is_empty() {
        return "% No completions available\n".to_string();
    }

    let mut out = String::new();
    for (cmd, desc) in entries {
        out.push_str(&format!("  {:<20} {}\n", cmd, desc));
    }
    out
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_help_exec_root() {
        let output = help_for_context(&[], CliMode::Exec);
        assert!(output.contains("show"), "missing show: {}", output);
        assert!(
            output.contains("configure"),
            "missing configure: {}",
            output
        );
        assert!(output.contains("write"), "missing write: {}", output);
        assert!(output.contains("exit"), "missing exit: {}", output);
    }

    #[test]
    fn test_help_show_bgp() {
        let output = help_for_context(&["show", "bgp"], CliMode::Exec);
        assert!(output.contains("summary"), "missing summary: {}", output);
        assert!(
            output.contains("neighbors"),
            "missing neighbors: {}",
            output
        );
    }

    #[test]
    fn test_help_config_root() {
        let output = help_for_context(&[], CliMode::Config);
        assert!(output.contains("neighbor"), "missing neighbor: {}", output);
        assert!(output.contains("no"), "missing no: {}", output);
        assert!(output.contains("exit"), "missing exit: {}", output);
    }

    #[test]
    fn test_help_show_root() {
        let output = help_for_context(&["show"], CliMode::Exec);
        assert!(output.contains("bgp"), "missing bgp: {}", output);
        assert!(output.contains("ip"), "missing ip: {}", output);
        assert!(output.contains("ipv6"), "missing ipv6: {}", output);
        assert!(
            output.contains("running-config"),
            "missing running-config: {}",
            output
        );
        assert!(output.contains("bfd"), "missing bfd: {}", output);
        assert!(output.contains("diff"), "missing diff: {}", output);
    }

    #[test]
    fn test_help_unknown_context_returns_no_completions() {
        let output = help_for_context(&["unknown", "command"], CliMode::Exec);
        assert!(
            output.contains("% No completions available"),
            "expected no-completions: {}",
            output
        );
    }

    #[test]
    fn test_clear_bgp_peer_token_parsing() {
        // Verify "clear bgp peer 10.0.0.1 shutdown reason maintenance window" splits correctly
        let line = "clear bgp peer 10.0.0.1 shutdown reason maintenance window";
        let tokens: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(tokens[0], "clear");
        assert_eq!(tokens[1], "bgp");
        assert_eq!(tokens[2], "peer");
        assert_eq!(tokens[3], "10.0.0.1");
        assert_eq!(tokens[4], "shutdown");
        assert_eq!(tokens[5], "reason");
        // rest @ .. captures remaining tokens
        let rest = &tokens[6..];
        assert_eq!(rest.join(" "), "maintenance window");
    }

    #[test]
    fn test_clear_bgp_peer_addr_formatting() {
        // Verify IPv4 addr gets :179 appended, IPv6 with port stays as-is
        let addr_v4 = "10.0.0.1";
        let peer_str = if addr_v4.contains(':') {
            addr_v4.to_string()
        } else {
            format!("{addr_v4}:179")
        };
        assert_eq!(peer_str, "10.0.0.1:179");

        let addr_v6 = "[::1]:179";
        let peer_str_v6 = if addr_v6.contains(':') {
            addr_v6.to_string()
        } else {
            format!("{addr_v6}:179")
        };
        assert_eq!(peer_str_v6, "[::1]:179");
    }

    #[test]
    fn test_help_clear_bgp() {
        let output = help_for_context(&["clear", "bgp"], CliMode::Exec);
        assert!(output.contains("peer"), "missing peer: {}", output);
    }

    #[test]
    fn test_help_clear_root() {
        let output = help_for_context(&["clear"], CliMode::Exec);
        assert!(output.contains("bgp"), "missing bgp: {}", output);
    }

    #[test]
    fn test_help_root_includes_clear() {
        let output = help_for_context(&[], CliMode::Exec);
        assert!(output.contains("clear"), "missing clear: {}", output);
    }

    #[test]
    fn test_build_peer_as_map() {
        use openrouter::management::server::openrouter_v1::PeerConfigProto;
        let config = RouterConfigProto {
            peers: vec![
                PeerConfigProto {
                    address: "10.0.0.1".to_string(),
                    remote_as: 65001,
                    ..Default::default()
                },
                PeerConfigProto {
                    address: "10.0.0.2".to_string(),
                    remote_as: 65002,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let map = build_peer_as_map(&config);
        assert_eq!(map.get("10.0.0.1"), Some(&65001));
        assert_eq!(map.get("10.0.0.2"), Some(&65002));
    }
}
