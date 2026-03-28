/// GR restart state file path (RFC 4724 §4.1 restarting speaker support).
const GR_STATE_PATH: &str = "/tmp/openrouter-gr-state";

/// Detect if this startup is a graceful restart.
///
/// Returns `true` if the GR state file exists (written by the previous instance
/// on clean shutdown). The file is removed after detection to prevent stale state
/// from persisting across unclean restarts.
pub(crate) fn detect_restart() -> bool {
    let path = std::path::Path::new(GR_STATE_PATH);
    if path.exists() {
        tracing::info!("GR restart state file found — this is a graceful restart");
        let _ = std::fs::remove_file(path);
        true
    } else {
        false
    }
}

/// Write the GR restart state file.
///
/// Called on clean shutdown (SIGTERM / ctrl-c) to signal to the next startup
/// that graceful restart is in progress.
pub(crate) fn write_restart_state() {
    let _ = std::fs::write(GR_STATE_PATH, b"restarting\n");
    tracing::info!("GR restart state file written");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_restart_returns_true_when_file_exists() {
        // Write the state file manually then call detect_restart with a custom path.
        // Since detect_restart uses a fixed path, we test it directly.
        // First ensure no leftover state file from a previous run.
        let _ = std::fs::remove_file(GR_STATE_PATH);

        // Write the file
        std::fs::write(GR_STATE_PATH, b"restarting\n").unwrap();

        let result = detect_restart();
        assert!(
            result,
            "detect_restart must return true when state file exists"
        );
        // File should be removed after detection
        assert!(
            !std::path::Path::new(GR_STATE_PATH).exists(),
            "state file must be removed after detection"
        );
    }

    #[test]
    fn detect_restart_returns_false_when_file_absent() {
        // Ensure no state file
        let _ = std::fs::remove_file(GR_STATE_PATH);
        let result = detect_restart();
        assert!(
            !result,
            "detect_restart must return false when state file is absent"
        );
    }
}
