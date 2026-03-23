mod completer;
mod display;
mod prompt;

use anyhow::Result;
use clap::Parser;
use prompt::{CliMode, RouterPrompt};
use reedline::{FileBackedHistory, Reedline, Signal};
use std::time::Duration;
use tokio::runtime::Handle;

use openrouter::management::server::openrouter_v1::management_service_client::ManagementServiceClient;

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

    let _client = ManagementServiceClient::new(channel);

    // Capture the tokio runtime handle for use inside spawn_blocking
    let _handle = Handle::current();

    // Run the REPL loop in a blocking thread (reedline is synchronous)
    tokio::task::spawn_blocking(move || -> Result<()> {
        let history = Box::new(
            FileBackedHistory::with_file(1000, ".openrouter_history".into())
                .map_err(|e| anyhow::anyhow!("history error: {}", e))?,
        );

        let mut editor = Reedline::create().with_history(history);
        let mut mode = CliMode::Exec;

        loop {
            match editor.read_line(&RouterPrompt { mode }) {
                Ok(Signal::Success(line)) => {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    match line {
                        "exit" | "quit" => {
                            if mode == CliMode::Config {
                                mode = CliMode::Exec;
                            } else {
                                break;
                            }
                        }
                        "configure terminal" | "conf t" => {
                            mode = CliMode::Config;
                        }
                        _ => {
                            println!("% Unknown command: {}", line);
                        }
                    }
                }
                Ok(Signal::CtrlC) => {
                    println!("^C");
                }
                Ok(Signal::CtrlD) => {
                    break;
                }
                Err(e) => {
                    eprintln!("Error reading line: {}", e);
                    break;
                }
            }
        }

        Ok::<_, anyhow::Error>(())
    })
    .await??;

    Ok(())
}
