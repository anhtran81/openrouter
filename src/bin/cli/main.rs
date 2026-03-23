mod commands;
mod completer;
mod display;
mod prompt;

use anyhow::Result;
use clap::Parser;
use prompt::{CliMode, RouterPrompt};
use reedline::{
    ColumnarMenu, Emacs, FileBackedHistory, KeyCode, KeyModifiers, MenuBuilder, Reedline,
    ReedlineEvent, ReedlineMenu, Signal,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;

use openrouter::management::server::openrouter_v1::{
    management_service_client::ManagementServiceClient, GetConfigRequest,
};

/// OpenRouter interactive CLI — connects to the router gRPC management interface.
#[derive(Parser, Debug)]
#[command(name = "openrouter-cli", about = "Interactive CLI for OpenRouter")]
struct Args {
    /// gRPC management server address
    #[arg(long, default_value = "http://[::1]:50051")]
    address: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Connect to gRPC endpoint
    let channel = tonic::transport::Endpoint::from_shared(args.address)?
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .connect()
        .await?;

    let mut client = ManagementServiceClient::new(channel.clone());

    // Shared peer address cache for tab completer
    let peer_addrs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let peer_addrs_for_completer = Arc::clone(&peer_addrs);
    let peer_addrs_for_refresh = Arc::clone(&peer_addrs);

    // Populate initial peer address cache
    if let Ok(resp) = client.get_config(GetConfigRequest {}).await {
        if let Some(config) = resp.into_inner().config {
            let addrs: Vec<String> = config.peers.iter().map(|p| p.address.clone()).collect();
            if let Ok(mut locked) = peer_addrs.lock() {
                *locked = addrs;
            }
        }
    }

    // Clone client for use inside spawn_blocking
    let mut client = ManagementServiceClient::new(channel);

    // Capture the tokio runtime handle for use inside spawn_blocking
    let handle = Handle::current();

    // Run the REPL loop in a blocking thread (reedline is synchronous)
    tokio::task::spawn_blocking(move || -> Result<()> {
        let history = Box::new(
            FileBackedHistory::with_file(1000, ".openrouter_history".into())
                .map_err(|e| anyhow::anyhow!("history error: {}", e))?,
        );

        // Build a static completer — we swap it based on mode by rebuilding Reedline each time
        // Instead, we use RouterCompleter which holds a shared Arc<Mutex<Vec<String>>> for peers
        // and reads mode from its own mutable field. Since Reedline owns the completer,
        // we rebuild the editor when mode changes (simple approach for v2.2).
        //
        // Alternative: use DefaultCompleter for now, extend in future with dynamic peer addresses.
        // We use our custom RouterCompleter via the completer field.

        let mut reedline_completer = completer::RouterCompleter::new();
        // Connect the shared peer address cache to the completer
        reedline_completer.peer_addrs = Arc::clone(&peer_addrs_for_completer);

        let completion_menu = Box::new(ColumnarMenu::default().with_name("completion_menu"));

        // Set up Tab keybinding for completion menu
        let mut keybindings = reedline::default_emacs_keybindings();
        keybindings.add_binding(
            KeyModifiers::NONE,
            KeyCode::Tab,
            ReedlineEvent::UntilFound(vec![
                ReedlineEvent::Menu("completion_menu".to_string()),
                ReedlineEvent::MenuNext,
            ]),
        );
        let edit_mode = Box::new(Emacs::new(keybindings));

        let mut editor = Reedline::create()
            .with_completer(Box::new(reedline_completer))
            .with_menu(ReedlineMenu::EngineCompleter(completion_menu))
            .with_history(history)
            .with_edit_mode(edit_mode);

        let mut mode = CliMode::Exec;

        loop {
            match editor.read_line(&RouterPrompt { mode }) {
                Ok(Signal::Success(line)) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }

                    // Handle ? help suffix (before dispatching, avoids gRPC call)
                    if trimmed.ends_with('?') {
                        let prefix = trimmed.trim_end_matches('?').trim();
                        let tokens: Vec<&str> = if prefix.is_empty() {
                            vec![]
                        } else {
                            prefix.split_whitespace().collect()
                        };
                        print!("{}", commands::help_for_context(&tokens, mode));
                        continue;
                    }

                    // Handle exit in exec mode — terminates the REPL
                    if (trimmed == "exit" || trimmed == "quit") && mode == CliMode::Exec {
                        break;
                    }

                    // Dispatch command via gRPC (runs synchronously via block_on)
                    match handle.block_on(commands::dispatch_command(
                        &mut client,
                        &mut mode,
                        trimmed,
                    )) {
                        Ok(output) => {
                            if !output.is_empty() {
                                print!("{}", output);
                            }
                        }
                        Err(e) => eprintln!("{}", e),
                    }

                    // Refresh peer address cache after commands that may change peer config
                    let should_refresh = trimmed.starts_with("neighbor")
                        || trimmed.starts_with("no neighbor")
                        || trimmed == "write"
                        || trimmed == "save";
                    if should_refresh {
                        if let Ok(resp) =
                            handle.block_on(client.get_config(GetConfigRequest {}))
                        {
                            if let Some(config) = resp.into_inner().config {
                                let addrs: Vec<String> =
                                    config.peers.iter().map(|p| p.address.clone()).collect();
                                if let Ok(mut locked) = peer_addrs_for_refresh.lock() {
                                    *locked = addrs;
                                }
                            }
                        }
                    }
                }
                Ok(Signal::CtrlC) => {
                    // Ctrl-C cancels current input; continue
                    continue;
                }
                Ok(Signal::CtrlD) => {
                    // Ctrl-D exits
                    break;
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    break;
                }
            }
        }

        Ok::<_, anyhow::Error>(())
    })
    .await??;

    Ok(())
}
