use reedline::{Completer, Span, Suggestion};
use std::sync::{Arc, Mutex};

/// CLI operating mode — mirrored from prompt.rs.
/// Defined here to avoid circular dependency during parallel plan development.
/// Plan 03 will unify this into a shared import.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum CliMode {
    #[default]
    Exec,
    Config,
}

/// Context-sensitive tab completer for the OpenRouter interactive CLI.
///
/// Implements reedline's `Completer` trait to provide command suggestions
/// based on the current input and CLI mode (exec vs config).
pub struct RouterCompleter {
    /// Cached peer IP addresses (without port) refreshed by the main REPL loop.
    pub peer_addrs: Arc<Mutex<Vec<String>>>,
    /// Current CLI mode — updated by the REPL loop before each read_line call.
    pub mode: CliMode,
}

impl RouterCompleter {
    /// Create a new completer with no cached peers in Exec mode.
    pub fn new() -> Self {
        Self {
            peer_addrs: Arc::new(Mutex::new(Vec::new())),
            mode: CliMode::Exec,
        }
    }

    /// Compute completions for exec mode.
    fn exec_completions(&self, tokens: &[&str], partial: &str) -> Vec<String> {
        match tokens {
            // Root level
            [] => filter_candidates(
                &["configure", "exit", "show", "write"],
                partial,
            ),
            ["show"] => filter_candidates(
                &["bfd", "bgp", "diff", "ip", "ipv6", "running-config"],
                partial,
            ),
            ["show", "bgp"] => filter_candidates(&["neighbors", "summary"], partial),
            ["show", "ip"] => filter_candidates(&["route"], partial),
            ["show", "ipv6"] => filter_candidates(&["route"], partial),
            ["show", "bfd"] => filter_candidates(&["peers"], partial),
            // Already fully specified or unknown path
            _ => vec![],
        }
    }

    /// Compute completions for config mode.
    fn config_completions(&self, tokens: &[&str], partial: &str) -> Vec<String> {
        let peers = self
            .peer_addrs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let peer_refs: Vec<&str> = peers.iter().map(|s| s.as_str()).collect();

        match tokens {
            // Root level
            [] => filter_candidates(&["exit", "neighbor", "no"], partial),
            ["neighbor"] => filter_candidates(&peer_refs, partial),
            ["neighbor", _addr] => filter_candidates(&["shutdown"], partial),
            ["no"] => filter_candidates(&["neighbor"], partial),
            ["no", "neighbor"] => filter_candidates(&peer_refs, partial),
            ["no", "neighbor", _addr] => filter_candidates(&["shutdown"], partial),
            _ => vec![],
        }
    }
}

impl Default for RouterCompleter {
    fn default() -> Self {
        Self::new()
    }
}

impl Completer for RouterCompleter {
    fn complete(&mut self, line: &str, pos: usize) -> Vec<Suggestion> {
        let input = &line[..pos];

        // Determine if cursor is at a word boundary (trailing space) or mid-word
        let at_boundary = input.is_empty() || input.ends_with(' ');

        // Tokenize everything before the cursor
        let all_tokens: Vec<&str> = input.split_whitespace().collect();

        // Split into "completed tokens" and "partial word being typed"
        let (completed_tokens, partial): (&[&str], &str) = if at_boundary {
            // All tokens are complete; partial is empty
            (all_tokens.as_slice(), "")
        } else {
            // Last token is still being typed
            if all_tokens.is_empty() {
                (&[], "")
            } else {
                let split_at = all_tokens.len() - 1;
                (&all_tokens[..split_at], all_tokens[split_at])
            }
        };

        // Get candidate strings
        let candidates = match self.mode {
            CliMode::Exec => self.exec_completions(completed_tokens, partial),
            CliMode::Config => self.config_completions(completed_tokens, partial),
        };

        // Compute span: replace the partial word at cursor
        let word_start = if at_boundary { pos } else { pos - partial.len() };
        let span = Span {
            start: word_start,
            end: pos,
        };

        candidates
            .into_iter()
            .map(|value| Suggestion {
                value,
                display_override: None,
                description: None,
                style: None,
                extra: None,
                span,
                append_whitespace: true,
                match_indices: None,
            })
            .collect()
    }
}

// ── Internal helpers ──────────────────────────────────────────────────────────

/// Filter a list of candidates by prefix match against `partial`.
/// If partial is empty, all candidates are returned.
fn filter_candidates(candidates: &[&str], partial: &str) -> Vec<String> {
    candidates
        .iter()
        .filter(|c| c.starts_with(partial))
        .map(|c| c.to_string())
        .collect()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use reedline::Completer;

    fn suggestion_values(suggestions: Vec<Suggestion>) -> Vec<String> {
        suggestions.into_iter().map(|s| s.value).collect()
    }

    // ── Exec mode completions ─────────────────────────────────────────────────

    #[test]
    fn test_completer_exec_root_empty_line() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        let suggestions = suggestion_values(c.complete("", 0));
        let mut sorted = suggestions.clone();
        sorted.sort();
        assert_eq!(sorted, vec!["configure", "exit", "show", "write"]);
    }

    #[test]
    fn test_completer_exec_partial_sh() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        let suggestions = suggestion_values(c.complete("sh", 2));
        assert_eq!(suggestions, vec!["show"]);
    }

    #[test]
    fn test_completer_exec_show_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        // "show " — cursor at boundary after show
        let suggestions = suggestion_values(c.complete("show ", 5));
        let mut sorted = suggestions;
        sorted.sort();
        assert_eq!(sorted, vec!["bfd", "bgp", "diff", "ip", "ipv6", "running-config"]);
    }

    #[test]
    fn test_completer_exec_show_bgp_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        let suggestions = suggestion_values(c.complete("show bgp ", 9));
        let mut sorted = suggestions;
        sorted.sort();
        assert_eq!(sorted, vec!["neighbors", "summary"]);
    }

    #[test]
    fn test_completer_exec_show_ip_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        let suggestions = suggestion_values(c.complete("show ip ", 8));
        assert_eq!(suggestions, vec!["route"]);
    }

    #[test]
    fn test_completer_exec_show_ipv6_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        let suggestions = suggestion_values(c.complete("show ipv6 ", 10));
        assert_eq!(suggestions, vec!["route"]);
    }

    #[test]
    fn test_completer_exec_show_bfd_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Exec;
        let suggestions = suggestion_values(c.complete("show bfd ", 9));
        assert_eq!(suggestions, vec!["peers"]);
    }

    // ── Config mode completions ───────────────────────────────────────────────

    #[test]
    fn test_completer_config_root_empty_line() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Config;
        let suggestions = suggestion_values(c.complete("", 0));
        let mut sorted = suggestions;
        sorted.sort();
        assert_eq!(sorted, vec!["exit", "neighbor", "no"]);
    }

    #[test]
    fn test_completer_config_neighbor_shows_peers() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Config;
        {
            let mut peers = c.peer_addrs.lock().unwrap();
            peers.push("10.0.0.1".to_string());
            peers.push("10.0.0.2".to_string());
        }
        let suggestions = suggestion_values(c.complete("neighbor ", 9));
        let mut sorted = suggestions;
        sorted.sort();
        assert_eq!(sorted, vec!["10.0.0.1", "10.0.0.2"]);
    }

    #[test]
    fn test_completer_config_neighbor_addr_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Config;
        {
            let mut peers = c.peer_addrs.lock().unwrap();
            peers.push("10.0.0.1".to_string());
        }
        let input = "neighbor 10.0.0.1 ";
        let suggestions = suggestion_values(c.complete(input, input.len()));
        assert_eq!(suggestions, vec!["shutdown"]);
    }

    #[test]
    fn test_completer_config_no_neighbor_shows_peers() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Config;
        {
            let mut peers = c.peer_addrs.lock().unwrap();
            peers.push("10.0.0.1".to_string());
        }
        let input = "no neighbor ";
        let suggestions = suggestion_values(c.complete(input, input.len()));
        assert_eq!(suggestions, vec!["10.0.0.1"]);
    }

    #[test]
    fn test_completer_config_no_neighbor_addr_subcommands() {
        let mut c = RouterCompleter::new();
        c.mode = CliMode::Config;
        {
            let mut peers = c.peer_addrs.lock().unwrap();
            peers.push("10.0.0.1".to_string());
        }
        let input = "no neighbor 10.0.0.1 ";
        let suggestions = suggestion_values(c.complete(input, input.len()));
        assert_eq!(suggestions, vec!["shutdown"]);
    }
}
