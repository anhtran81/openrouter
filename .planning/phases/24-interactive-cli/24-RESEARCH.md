# Phase 24: Interactive CLI - Research

**Researched:** 2026-03-23
**Domain:** Rust interactive REPL (reedline), tonic gRPC client, CLI binary architecture
**Confidence:** HIGH

## Summary

Phase 24 delivers a standalone `openrouter-cli` binary that wraps reedline for interactive line editing and calls the existing gRPC management server (already fully implemented in Phase 23) for all router state and config operations. The core technical challenge is threading: reedline's `read_line()` is a blocking synchronous call, but the binary needs a tokio runtime to make async gRPC calls. The solution is `tokio::task::spawn_blocking` — run the reedline loop on a blocking thread, and use `tokio::runtime::Handle::current().block_on(...)` inside that closure to make gRPC calls synchronously from the REPL's perspective.

The CLI layer is architecturally simple: a tree-based command dispatcher (plain match arms, not a library) receives parsed tokens, dispatches to a tonic-generated client stub, formats the response as fixed-width text, and prints it. The only non-trivial pieces are (1) the custom `Completer` trait implementation for context-sensitive tab completion and (2) the modal state machine tracking exec vs. config mode.

The gRPC API is already complete: `GetConfig`, `EditConfig`, `Get`, `SaveConfig`, `ShowDiff`, `ReloadConfig` all exist and are wired. The CLI is a thin presentation layer over those RPCs.

**Primary recommendation:** Use reedline 0.46.0 + tonic 0.14 (already in Cargo.toml). Run reedline in `spawn_blocking`, dispatch gRPC calls with `Handle::current().block_on(client.rpc(...))`. Build a hand-rolled tree completer — reedline's `DefaultCompleter` is word-list only and cannot do context-sensitive completions.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- Use `reedline` crate for the line editor (Nushell's editor, pure Rust, async-friendly, tab completion API)
- Separate binary (`openrouter-cli`) connecting to the router via gRPC — clean separation, supports remote connections
- Tree-based command registry — each node holds completions and handler function. Cisco-style hierarchical command structure
- Modal state machine for config mode — `configure terminal` changes prompt and available commands, `exit` returns to exec mode
- `show bgp summary` uses Cisco-style fixed-width columns: Neighbor, AS, State, PfxRcd, HoldTime, GR
- `show bgp neighbors <addr>` shows key fields: state, AS, hold time, capabilities, prefix counts, GR state, TCP-MD5 status — fits one screen
- `show ip route` and `show ipv6 route` use column format: Prefix, NextHop, ASPath, LocalPref — matches RibEntry proto
- `show running-config` serializes current RouterConfig to TOML and displays it — same format as startup.toml
- `neighbor X shutdown` sends gRPC EditConfig with admin_down field. Router tears down session with NOTIFICATION Cease
- `write` in CLI calls gRPC SaveConfig RPC (already implemented in Phase 23)
- Tab completion covers command keywords at each level + peer addresses for `neighbor` commands (fetched via Get RPC)
- `?` displays available commands/subcommands at current position with one-line descriptions

### Claude's Discretion
- Exact prompt string format (e.g., `openrouter#` vs `openrouter(config)#`)
- Color scheme for output (if any)
- Error message formatting for invalid commands
- gRPC connection timeout and retry behavior
- Whether to add `show bfd peers` stub (CLI-09) or defer to Phase 25

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| CLI-01 | User can launch interactive CLI with reedline REPL and command history | reedline 0.46.0 FileBackedHistory + Reedline::read_line loop |
| CLI-02 | User can tab-complete partial commands and get context help with `?` | Custom Completer impl + `?` intercepted before dispatch |
| CLI-03 | User can view BGP neighbor summary table (`show bgp summary`) | `Get` RPC → OperationalState.neighbors → fixed-width table format |
| CLI-04 | User can view detailed per-neighbor state (`show bgp neighbors [addr]`) | `Get` RPC → filter by addr → multi-line detail block |
| CLI-05 | User can view IPv4 and IPv6 routing tables (`show ip route`, `show ipv6 route`) | `Get` RPC → OperationalState.loc_rib → filter by prefix family |
| CLI-06 | User can view current running config (`show running-config`) | `GetConfig` RPC → RouterConfigProto → serialize to TOML |
| CLI-07 | User can enter config mode (`configure terminal`) and make changes | Modal state machine: CliMode enum, prompt changes, command set changes |
| CLI-08 | User can admin up/down a BGP neighbor (`shutdown` / `no shutdown`) | Config mode: `EditConfig` RPC with peer's admin_down field toggled |
| CLI-09 | User can view BFD session state (`show bfd peers`) | Stub returning "BFD not implemented" — BFD-01..05 land in Phase 25 |
</phase_requirements>

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| reedline | 0.46.0 | Line editor: history, tab completion, keybindings, prompt | Nushell's editor; richest Rust readline; clean `Completer` trait |
| tonic | 0.14 | gRPC client stubs | Already in Cargo.toml; project's established gRPC library |
| tokio | 1 | Async runtime for gRPC calls | Already in Cargo.toml |
| toml | 0.8 | Serialize RouterConfig for `show running-config` | Already in Cargo.toml; same serializer as startup.toml |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| clap | 4 | Binary argument parsing (--address flag for gRPC endpoint) | Already in Cargo.toml; use for `openrouter-cli --address [::]:50051` |
| anyhow | 1 | Error handling in CLI binary | Already in Cargo.toml |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| reedline (locked) | rustyline | rustyline is older, less featureful; reedline is actively maintained as Nushell's editor |
| hand-rolled tree completer | DefaultCompleter | DefaultCompleter does word-list only — can't do context-sensitive completions per command level |
| spawn_blocking | separate thread with std::sync channel | spawn_blocking is idiomatic tokio; separate thread is fine but more boilerplate |

**Installation:**
```bash
# Add to Cargo.toml [dependencies]:
reedline = "0.46"

# Add to Cargo.toml [[bin]]:
# [[bin]]
# name = "openrouter-cli"
# path = "src/bin/cli/main.rs"
```

**Version verification:** reedline 0.46.0 published 2026-02-28 (confirmed via lib.rs). tonic 0.14 already in Cargo.toml.

## Architecture Patterns

### Recommended Project Structure
```
src/
├── bin/
│   └── cli/
│       ├── main.rs          # binary entry: arg parse, gRPC connect, spawn_blocking REPL loop
│       ├── completer.rs     # RouterCompleter: implements reedline::Completer trait
│       ├── commands.rs      # dispatch_command(): parse tokens → gRPC call → format output
│       ├── display.rs       # format_bgp_summary(), format_rib(), format_neighbor_detail()
│       └── prompt.rs        # RouterPrompt: implements reedline::Prompt trait, mode-aware
```

### Pattern 1: spawn_blocking REPL Loop

reedline's `read_line()` is synchronous/blocking — it cannot be called from an async context without blocking the tokio thread pool. The pattern is to hand the reedline instance to `spawn_blocking` and use `Handle::current()` inside to make gRPC calls synchronously.

**What:** Run reedline loop on a dedicated blocking thread; call gRPC from inside using `handle.block_on()`
**When to use:** Any time a blocking I/O call (stdin) must coexist with async I/O (gRPC)

```rust
// Source: tokio docs https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html
// Pattern established for this project in STATE.md decisions

use tokio::runtime::Handle;

let handle = Handle::current();
tokio::task::spawn_blocking(move || {
    let mut editor = build_editor()?;
    let mut state = CliState::default();
    loop {
        match editor.read_line(&RouterPrompt::new(state.mode)) {
            Ok(Signal::Success(line)) => {
                let line = line.trim();
                if line.is_empty() { continue; }
                // Block on async gRPC from within the blocking thread
                match handle.block_on(dispatch(&mut client, &mut state, line)) {
                    Ok(output) => println!("{}", output),
                    Err(e) => eprintln!("Error: {e}"),
                }
            }
            Ok(Signal::CtrlD) | Ok(Signal::CtrlC) => break,
            Err(e) => { eprintln!("{e}"); break; }
        }
    }
    Ok::<_, anyhow::Error>(())
})
.await??;
```

### Pattern 2: Custom Completer for Context-Sensitive Completions

`DefaultCompleter` is word-list only — it cannot vary completions based on what's already typed. For Cisco-style hierarchical completions (`show bgp <TAB>` vs `neighbor <TAB>`), implement the `Completer` trait directly.

**What:** Custom struct implementing `reedline::Completer` that parses the current line and returns context-appropriate suggestions
**When to use:** Always for this phase — keyword completions at each level + dynamic peer addresses

```rust
// Source: reedline docs https://docs.rs/reedline/latest/reedline/trait.Completer.html

use reedline::{Completer, Suggestion, Span};

pub struct RouterCompleter {
    /// Cached peer addresses for dynamic `neighbor X` completion.
    /// Refreshed on each `?` / Tab from gRPC Get RPC.
    peer_addrs: Arc<Mutex<Vec<String>>>,
    mode: CliMode,
}

impl Completer for RouterCompleter {
    fn complete(&mut self, line: &str, pos: usize) -> Vec<Suggestion> {
        let tokens: Vec<&str> = line[..pos].split_whitespace().collect();
        let candidates = match tokens.as_slice() {
            [] | [""] => vec!["show", "configure", "write", "exit", "?"],
            ["show"] | ["sh"] => vec!["bgp", "ip", "ipv6", "running-config", "bfd"],
            ["show", "bgp"] => vec!["summary", "neighbors"],
            ["show", "ip"] => vec!["route"],
            ["show", "ipv6"] => vec!["route"],
            ["show", "bfd"] => vec!["peers"],
            ["neighbor"] if self.mode == CliMode::Config => {
                return self.peer_addr_suggestions(line, pos);
            }
            _ => vec![],
        };
        let word_start = line[..pos].rfind(' ').map(|i| i + 1).unwrap_or(0);
        let span = Span::new(word_start, pos);
        candidates.iter()
            .filter(|c| c.starts_with(&line[word_start..pos]))
            .map(|c| Suggestion { value: c.to_string(), description: None, style: None,
                                  extra: None, span, append_whitespace: true })
            .collect()
    }
}
```

### Pattern 3: Modal Prompt (exec vs. config mode)

Cisco-style CLIs have two modes: exec (read-only show commands) and config (write operations). Implement with an enum and a `Prompt` that reads current mode.

```rust
// Source: reedline docs https://docs.rs/reedline/latest/reedline/trait.Prompt.html

#[derive(Clone, Copy, PartialEq, Default)]
pub enum CliMode { #[default] Exec, Config }

pub struct RouterPrompt { pub mode: CliMode }

impl Prompt for RouterPrompt {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        match self.mode {
            CliMode::Exec   => Cow::Borrowed("openrouter"),
            CliMode::Config => Cow::Borrowed("openrouter(config)"),
        }
    }
    fn render_prompt_indicator(&self, _: PromptEditMode) -> Cow<'_, str> {
        Cow::Borrowed("# ")
    }
    fn render_prompt_right(&self) -> Cow<'_, str> { Cow::Borrowed("") }
    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> { Cow::Borrowed("... ") }
    fn render_prompt_history_search_indicator(&self, _: PromptHistorySearch) -> Cow<'_, str> {
        Cow::Borrowed("(search) ")
    }
}
```

### Pattern 4: `?` Help Interception

reedline does not have a built-in `?` help key. Intercept it in the dispatch loop before sending to reedline: if the line ends in `?`, strip it, compute the token context, and print available completions without executing.

```rust
// In dispatch_command():
if line.ends_with('?') {
    let prefix = line.trim_end_matches('?').trim_end();
    let completions = completer.complete(prefix, prefix.len());
    for s in &completions {
        println!("  {:<20} {}", s.value, s.description.as_deref().unwrap_or(""));
    }
    return Ok(());
}
```

### Pattern 5: gRPC Client Connection in CLI Binary

Tonic client is async. Create the client in the async `main`, clone it cheaply into the spawn_blocking closure.

```rust
// Source: tonic docs https://docs.rs/tonic/latest/tonic/transport/struct.Channel.html

use openrouter::management::server::openrouter_v1::management_service_client::ManagementServiceClient;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let addr = args.address.unwrap_or_else(|| "http://[::1]:50051".to_string());
    let channel = tonic::transport::Endpoint::from_shared(addr)?
        .connect()
        .await
        .context("Failed to connect to openrouter daemon")?;
    let client = ManagementServiceClient::new(channel);
    // client is Clone (cheap, uses tower Buffer internally)
    run_repl(client).await
}
```

### Pattern 6: admin_down shutdown via EditConfig

The proto `PeerConfigProto` does not have an `admin_down` field today. The `neighbor X shutdown` command must add `admin_down: bool` to the proto OR use a separate gRPC RPC. Based on the CONTEXT.md decision ("sends gRPC EditConfig with admin_down field"), the proto must be extended.

**Critical:** The current `PeerConfigProto` in `openrouter.proto` has no `admin_down` field. This is a proto schema change needed in Wave 1 before shutdown/no-shutdown can work.

### Anti-Patterns to Avoid
- **Calling `read_line()` directly from async context:** Blocks the tokio event loop thread — use `spawn_blocking` always
- **Using `DefaultCompleter` for all completions:** It does word-list matching only; context-sensitive completions require a custom `Completer` impl
- **Building a CLI framework library inside the binary:** Overcomplicated; plain match arms for command dispatch are sufficient for 9 commands
- **Re-fetching peer addresses on every keystroke for Tab:** Expensive gRPC round-trip per keystroke; cache peer list in `Arc<Mutex<Vec<String>>>`, refresh only on explicit `?` or a dedicated refresh interval

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Line editing + history | Custom stdin reader with raw terminal | reedline | Terminal raw mode, history search, cursor movement, Unicode — enormous edge-case surface |
| Argument parsing for binary flags | Custom argv parser | clap (already in Cargo.toml) | Already used in project; handles --help, types, validation |
| gRPC client stubs | Hand-written HTTP/2 | tonic-generated from proto | Already generated in the build; client types available as `management_service_client::ManagementServiceClient` |
| TOML serialization for `show running-config` | Custom formatter | `toml::to_string_pretty()` | Already in Cargo.toml; produces identical format to startup.toml |

**Key insight:** The CLI is a presentation layer — every non-trivial operation (state retrieval, config mutation, persistence) is already implemented in the gRPC server. The binary's job is: parse → RPC → format → print.

## Common Pitfalls

### Pitfall 1: Blocking the tokio runtime with read_line()
**What goes wrong:** Calling `line_editor.read_line()` directly inside an `async fn` blocks the thread executing the tokio task. If the runtime uses the default multi-thread scheduler with limited threads, this can starve other async tasks (including the gRPC responses you're waiting for).
**Why it happens:** reedline is synchronous — it uses raw terminal I/O under the hood.
**How to avoid:** Always run the reedline loop inside `tokio::task::spawn_blocking(...)`. Use `Handle::current().block_on(async_fn())` inside the closure when you need to make gRPC calls.
**Warning signs:** gRPC calls hang, or the prompt never appears after connection.

### Pitfall 2: admin_down field missing from PeerConfigProto
**What goes wrong:** `neighbor X shutdown` cannot be implemented with `EditConfig` because `PeerConfigProto` has no `admin_down` field in the current proto definition.
**Why it happens:** The proto was designed for config management, not operational state changes. Admin shutdown is operational.
**How to avoid:** Add `bool admin_down = 8;` to `PeerConfigProto` in Wave 1 (or add a dedicated `AdminShutdown` RPC). The router must also handle admin_down in its event loop to send NOTIFICATION Cease.
**Warning signs:** CLI-08 cannot be tested without this proto change.

### Pitfall 3: Incomplete IPv6 RIB filtering for `show ipv6 route`
**What goes wrong:** `OperationalState.loc_rib` contains both IPv4 and IPv6 prefixes mixed together. If the display formatter doesn't filter by address family, `show ip route` shows IPv6 entries and vice versa.
**Why it happens:** The `RibEntry.prefix` field is a string — family detection requires parsing the prefix.
**How to avoid:** Parse `prefix` as `IpNetwork` using `ipnetwork` crate (already in Cargo.toml). Filter `is_ipv4()`/`is_ipv6()` in the display layer.
**Warning signs:** `show ip route` shows `::/0` entries; `show ipv6 route` shows `0.0.0.0/0`.

### Pitfall 4: Tab completion breaks on partial peer address
**What goes wrong:** User types `neighbor 10.0.0<TAB>` — the completer fetches peer addresses but the Span is wrong, causing the completion to insert the full address after the partial prefix rather than completing it in place.
**Why it happens:** `Span::new(start, end)` must exactly cover the word being completed (from last whitespace to cursor position).
**How to avoid:** Calculate `word_start` as `line[..pos].rfind(' ').map(|i| i+1).unwrap_or(0)`. Use that as the span start.
**Warning signs:** Tab completion inserts duplicate text or misplaces the cursor.

### Pitfall 5: `show running-config` produces non-deterministic output
**What goes wrong:** If `RouterConfig` contains any `HashMap` fields, `toml::to_string_pretty()` serializes them in non-deterministic key order, causing the output to change on each invocation.
**Why it happens:** `HashMap` iteration order is randomized in Rust.
**How to avoid:** Confirmed in STATE.md decisions: check for HashMap in RouterConfig. The concern is already noted. Use `BTreeMap` or `Vec` for any map-like fields if needed.
**Warning signs:** `show running-config` output differs between calls with no config changes.

### Pitfall 6: `show bgp neighbors <addr>` address format mismatch
**What goes wrong:** User types `show bgp neighbors 10.0.0.1` but `BgpNeighborSummary.peer_address` is stored as `10.0.0.1:179` (SocketAddr string). Exact string match fails to find the peer.
**Why it happens:** The gRPC proto stores peer_address as a SocketAddr string including port.
**How to avoid:** Strip the port from `peer_address` when comparing, or accept both forms (with and without `:179`) in the CLI parser.
**Warning signs:** `show bgp neighbors 10.0.0.1` returns "peer not found" even when the session is Established.

## Code Examples

Verified patterns from official sources:

### reedline Editor Setup with History and Completions
```rust
// Source: https://docs.rs/reedline/latest/reedline/struct.Reedline.html
// Source: reedline examples/completions.rs on GitHub

use reedline::{
    default_emacs_keybindings, ColumnarMenu, DefaultHistory, Emacs,
    KeyCode, KeyModifiers, Reedline, ReedlineEvent, ReedlineMenu,
    Signal, MenuBuilder,
};

fn build_editor(completer: Box<dyn Completer>) -> anyhow::Result<Reedline> {
    let history = Box::new(
        FileBackedHistory::with_file(1000, ".openrouter_history".into())?
    );

    let completion_menu = Box::new(
        ColumnarMenu::default().with_name("completion_menu")
    );

    let mut keybindings = default_emacs_keybindings();
    keybindings.add_binding(
        KeyModifiers::NONE,
        KeyCode::Tab,
        ReedlineEvent::UntilFound(vec![
            ReedlineEvent::Menu("completion_menu".to_string()),
            ReedlineEvent::MenuNext,
        ]),
    );

    let edit_mode = Box::new(Emacs::new(keybindings));

    let editor = Reedline::create()
        .with_completer(completer)
        .with_menu(ReedlineMenu::EngineCompleter(completion_menu))
        .with_history(history)
        .with_edit_mode(edit_mode);

    Ok(editor)
}
```

### Reedline Signal Handling Loop
```rust
// Source: reedline examples/demo.rs on GitHub

loop {
    match editor.read_line(&prompt) {
        Ok(Signal::Success(buffer)) => {
            let line = buffer.trim();
            if line.is_empty() { continue; }
            if line == "exit" { break; }
            // dispatch command
        }
        Ok(Signal::CtrlC) => { eprintln!("^C"); continue; }
        Ok(Signal::CtrlD) => break,
        Err(e) => { eprintln!("Error: {e}"); break; }
    }
}
```

### Fixed-Width BGP Summary Table
```rust
// Cisco-style format from CONTEXT.md decisions
fn format_bgp_summary(neighbors: &[BgpNeighborSummary]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<18} {:>6} {:>12} {:>8} {:>10} {:>15}\n",
        "Neighbor", "AS", "State", "PfxRcd", "HoldTime", "GR"
    ));
    out.push_str(&"-".repeat(72));
    out.push('\n');
    for n in neighbors {
        out.push_str(&format!(
            "{:<18} {:>6} {:>12} {:>8} {:>10} {:>15}\n",
            n.peer_address.split(':').next().unwrap_or(&n.peer_address),
            // AS not in BgpNeighborSummary — need GetConfig cross-reference
            "?",
            n.state,
            n.prefixes_received,
            if n.negotiated_hold_time == 0 { "N/A".to_string() }
            else { n.negotiated_hold_time.to_string() },
            n.gr_state,
        ));
    }
    out
}
```

**Note:** `BgpNeighborSummary` does not include `remote_as`. To show AS in the summary, the CLI must either (a) call `GetConfig` to cross-reference peers by address, or (b) the proto is extended with `remote_as`. Option (a) is simpler.

### tonic Client Connection
```rust
// Source: https://docs.rs/tonic/latest/tonic/transport/struct.Channel.html

use management_service_client::ManagementServiceClient;

let channel = tonic::transport::Endpoint::from_shared(grpc_addr)?
    .connect_timeout(Duration::from_secs(5))
    .timeout(Duration::from_secs(30))
    .connect()
    .await
    .context("cannot connect to openrouter daemon — is it running?")?;

let client = ManagementServiceClient::new(channel);
// client is Clone (tower Buffer internally)
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| rustyline (readline binding) | reedline (pure Rust) | ~2021 (Nushell 0.60) | No C dependency, better async story, richer API |
| Global word-list completers | Custom `Completer` trait implementations | reedline since 0.x | Context-sensitive completions per command position |
| `extern "C"` readline | reedline | N/A for new projects | Pure Rust, no unsafe, no libreadline dependency |

**Deprecated/outdated:**
- `rustyline`: Still maintained but reedline is now the more active project. Not deprecated but reedline is the modern choice for new Rust CLIs.
- `linefeed` crate: Largely unmaintained. Do not use.

## Open Questions

1. **admin_down in PeerConfigProto**
   - What we know: Current proto has no `admin_down` field; CONTEXT.md says `neighbor X shutdown` sends `EditConfig` with `admin_down` field
   - What's unclear: Whether to add `admin_down: bool` to `PeerConfigProto` OR add a dedicated `AdminShutdown(peer_addr)` gRPC RPC
   - Recommendation: Add `bool admin_down = 8;` to `PeerConfigProto` — simplest change, no new RPC needed. Router event loop must detect the field change and send NOTIFICATION Cease.

2. **remote_as in BGP summary**
   - What we know: `BgpNeighborSummary` proto does not include `remote_as`
   - What's unclear: Whether to cross-reference via `GetConfig` on each `show bgp summary` call
   - Recommendation: Call `GetConfig` once per `show bgp summary`, build a `HashMap<IpAddr, u32>` peer→AS, use for display. Two RPCs is fine for a CLI show command.

3. **CLI-09: show bfd peers — stub or real?**
   - What we know: BFD is Phase 25. CONTEXT.md says Claude may add a stub or defer.
   - What's unclear: Whether a stub now prevents clean integration in Phase 25
   - Recommendation: Add the stub in Phase 24 (returns "% BFD not configured"). It documents the command exists and gives CLI-09 a green test without BFD implementation.

4. **ExternalPrinter for async BGP events**
   - What we know: reedline has `ExternalPrinter` (feature flag `external_printer`) for printing from concurrent threads while editing
   - What's unclear: Whether Phase 24 should wire up async BGP state-change notifications to the printer
   - Recommendation: Skip in v2.2. STATE.md already notes this as "low risk; fallback is no inline events." The feature is for future enhancement.

## Validation Architecture

nyquist_validation is enabled in .planning/config.json.

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`cargo test`) + tokio::test |
| Config file | Cargo.toml (dev-dependencies already include mockall, tempfile) |
| Quick run command | `cargo test --bin openrouter-cli 2>&1` |
| Full suite command | `cargo test 2>&1` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CLI-01 | REPL editor constructs without panic; history file written | unit | `cargo test -p openrouter --bin openrouter-cli test_editor_builds` | No — Wave 0 |
| CLI-02 | Completer returns correct suggestions for each command prefix | unit | `cargo test -p openrouter test_completer_` | No — Wave 0 |
| CLI-03 | format_bgp_summary() produces expected fixed-width rows | unit | `cargo test -p openrouter test_format_bgp_summary` | No — Wave 0 |
| CLI-04 | format_neighbor_detail() includes all required fields | unit | `cargo test -p openrouter test_format_neighbor_detail` | No — Wave 0 |
| CLI-05 | RIB filter correctly separates IPv4 and IPv6 prefixes | unit | `cargo test -p openrouter test_rib_filter_` | No — Wave 0 |
| CLI-06 | Running config serializes to TOML matching startup.toml format | unit | `cargo test -p openrouter test_running_config_toml` | No — Wave 0 |
| CLI-07 | CliMode transitions: exec→config on `configure terminal`, config→exec on `exit` | unit | `cargo test -p openrouter test_cli_mode_transition` | No — Wave 0 |
| CLI-08 | dispatch_command("neighbor 10.0.0.1 shutdown") calls EditConfig with admin_down=true | unit (mockall) | `cargo test -p openrouter test_neighbor_shutdown` | No — Wave 0 |
| CLI-09 | `show bfd peers` returns stub message without panic | unit | `cargo test -p openrouter test_bfd_stub` | No — Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --bin openrouter-cli 2>&1`
- **Per wave merge:** `cargo test 2>&1`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/bin/cli/main.rs` — binary entry point
- [ ] `src/bin/cli/completer.rs` — RouterCompleter unit tests (CLI-02)
- [ ] `src/bin/cli/display.rs` — format_* unit tests (CLI-03, CLI-04, CLI-05, CLI-06, CLI-09)
- [ ] `src/bin/cli/commands.rs` — dispatch unit tests with mockall gRPC client (CLI-07, CLI-08)
- [ ] `src/bin/cli/prompt.rs` — CliMode and RouterPrompt unit tests (CLI-07)
- [ ] `proto/openrouter.proto` — `admin_down` field in PeerConfigProto (CLI-08 unblocked)
- [ ] Cargo.toml `[[bin]]` entry for `openrouter-cli`
- [ ] Cargo.toml `[dependencies]` entry: `reedline = "0.46"`

## Sources

### Primary (HIGH confidence)
- https://docs.rs/reedline/latest/reedline/struct.Reedline.html — builder methods, read_line signature
- https://docs.rs/reedline/latest/reedline/trait.Completer.html — Completer trait: complete() signature, Suggestion struct
- https://docs.rs/reedline/latest/reedline/struct.ExternalPrinter.html — ExternalPrinter API, feature flag `external_printer`
- https://docs.rs/reedline/latest/reedline/trait.Prompt.html — Prompt trait: 5 required methods, Cow return types
- https://lib.rs/crates/reedline — reedline 0.46.0 published 2026-02-28, feature list
- https://docs.rs/tonic/latest/tonic/transport/struct.Channel.html — Channel::connect, clone semantics
- https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html — spawn_blocking for blocking I/O in async context

### Secondary (MEDIUM confidence)
- GitHub nushell/reedline examples/demo.rs — REPL loop pattern (Signal matching)
- GitHub nushell/reedline examples/completions.rs — ColumnarMenu, keybinding setup, DefaultCompleter
- GitHub nushell/reedline examples/custom_prompt.rs — Prompt trait implementation pattern

### Tertiary (LOW confidence)
- WebSearch: "tonic gRPC client rust spawn_blocking CLI binary pattern 2024" — general pattern confirmation

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — reedline 0.46.0 confirmed on lib.rs; tonic 0.14 already in Cargo.toml
- Architecture: HIGH — Prompt/Completer trait signatures confirmed from official docs; spawn_blocking pattern is standard tokio
- Pitfalls: HIGH for proto gap (admin_down), SocketAddr format mismatch (code inspection); MEDIUM for HashMap TOML order (noted in STATE.md, not independently verified)

**Research date:** 2026-03-23
**Valid until:** 2026-04-23 (reedline is active; tonic 0.14 API stable)
