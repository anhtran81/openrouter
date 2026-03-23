# Stack Research

**Domain:** CLI, config persistence, and BFD — additions to existing Rust BGP router
**Researched:** 2026-03-23
**Confidence:** HIGH

---

## Context: What Already Exists

Do not re-add or version-bump anything listed here. These are locked in `Cargo.toml`.

| Existing Crate | Version | Current Use |
|---------------|---------|-------------|
| `tokio` | 1 | Async runtime, `TcpListener`, `TcpStream`, timers |
| `serde` | 1 | Config deserialization |
| `toml` | 0.8 | TOML config file parsing |
| `clap` | 4 | CLI argument parsing (startup args) |
| `tracing` / `tracing-subscriber` | 0.1 / 0.3 | Structured logging |
| `socket2` | 0.6 | TCP-MD5, raw socket control |
| `libc` | 0.2 | setsockopt FFI |
| `tonic` / `prost` | 0.14 | gRPC management interface |
| `thiserror` / `anyhow` | 2 / 1 | Error types |
| `bytes` / `nom` | 1 / 7 | BGP wire codec |
| `ipnetwork` | 0.20 | Prefix types |
| `rtnetlink` / `netlink-packet-route` | 0.20 / 0.28 | FIB sync |
| `mockall` | 0.12 | Test mocking (dev-dep) |

---

## New Dependencies Required

Three new crates are needed. One existing crate gets a new usage pattern.

---

## Recommended Stack

### Core Technologies (NEW)

| Technology | Version | Purpose | Why Recommended |
|------------|---------|---------|-----------------|
| `reedline` | 0.46 | Interactive CLI line editor with tab completion | Powers NuShell; actively maintained (Feb 2026 release, ~120K downloads/month). Exposes a `Completer` trait (`fn complete(&mut self, line: &str, pos: usize) -> Vec<Suggestion>`) that maps directly to a Cisco-style hierarchical command tree. Supports `DefaultCompleter`, `ColumnarMenu` for graphical selection, fish-style hinting, history persistence, and Vi/Emacs keybindings. Richer than rustyline for tree-structured network CLI use cases because menus and syntax highlighting are first-class, not bolted on. |
| `similar` | 2.7 | Config diff (running vs startup) | Purpose-built text diff library by the author of `insta`. `TextDiff::from_lines()` produces unified diff output in ~5 lines. Dependency-free. Used as the diff engine for `show diff` between serialized running and startup TOML strings. 2.4M downloads/month, January 2025 release. |
| `toml_edit` | 0.25 | Round-trip-safe TOML read/write for config persistence | Unlike `toml` 0.8 (already installed), `toml_edit` preserves comments, key ordering, and whitespace during save. This matters because operators write config files manually and expect their formatting to survive a `save`. The `toml` crate is fine for load-only; `toml_edit` is required for the write path. 37M downloads/month, actively maintained by the cargo-edit team. |

### BFD Implementation Strategy

**No crate exists for RFC 5880 in Rust.** The `bfd` crate on crates.io is a reserved placeholder
with no code. This means BFD must be implemented from scratch using existing tokio infrastructure.

BFD is a well-bounded protocol. The full RFC 5880 control plane for asynchronous mode (the only
mode required for BGP integration) consists of:

- A 24-byte fixed control packet (no variable-length parsing complexity)
- A 4-state machine: Down → Init → Up → AdminDown
- Two timers per session: TX (send hellos) and detection (miss N hellos = Down)
- Timer negotiation: actual TX interval = `max(my_desired_min_tx, peer_required_min_rx)`

The existing tokio stack (`tokio::net::UdpSocket`, `tokio::time::interval`) is sufficient to
implement this. No additional crate is needed.

**RFC 5881 wire requirements (single-hop BFD for IPv4/IPv6):**
- Destination UDP port: **3784** (control), 3785 (echo — not needed for BGP)
- Source UDP port: ephemeral in range 49152–65535, fixed per session
- TTL/Hop Limit: **255** (set via `socket2::Socket::set_ttl()` before handing off to tokio)
- Source address: must be local interface address for the peer

### Supporting Libraries (existing crates, new usage)

| Library | Version | New Usage | Notes |
|---------|---------|-----------|-------|
| `tokio::time::interval` | 1 (installed) | BFD TX timer (send hellos at negotiated interval) | `tokio::time::interval` with `MissedTickBehavior::Delay` — avoids burst catch-up when the async runtime is under load |
| `tokio::time::timeout` | 1 (installed) | BFD detection timer (miss N × Rx interval = Down) | Simplest pattern: reset a `tokio::time::sleep` future on each received packet; if it fires, transition to Down |
| `tokio::net::UdpSocket` | 1 (installed) | BFD control packet send/receive | One UdpSocket per BFD session, bound to local interface address, connected to peer address |
| `socket2::Socket` | 0.6 (installed) | Set TTL=255 on BFD UDP socket before converting to tokio | Required by RFC 5881; `socket2::Socket::set_ttl(255)` then `tokio::net::UdpSocket::from_std()` |
| `serde` / `toml_edit` | 1 / 0.25 | Config persistence: serialize `RouterConfig` to TOML string, write to disk | `serde::Serialize` on `RouterConfig` already exists; `toml_edit::ser::to_document()` produces an editable `Document` for round-trip-safe save |

### Development Tools (no changes)

| Tool | Purpose | Notes |
|------|---------|-------|
| Containerlab + FRR | BFD interop test peer | FRR's `bfdd` daemon supports RFC 5880 single-hop. Config: `neighbor <addr> bfd` in `bgpd.conf`. The BFD session status is observable via `show bfd peers`. |
| BIRD 2.13 | BFD interop validation | BIRD supports BFD natively. Verify with `show bfd sessions` and `show protocols` to confirm BGP uses BFD. |

---

## Integration Points with Existing Code

### 1. CLI (`src/cli/`) — NEW MODULE

Run the interactive CLI in a dedicated thread via `tokio::task::spawn_blocking`, communicating
with the async router core via the existing gRPC client (or a direct `mpsc` channel if latency
matters). The CLI is a consumer of router state, not a source of truth.

```rust
// Wire reedline with a custom completer
let completer = Box::new(RouterCompleter::new()); // implements reedline::Completer
let mut engine = Reedline::create().with_completer(completer);
let prompt = DefaultPrompt::default();

loop {
    match engine.read_line(&prompt) {
        Ok(Signal::Success(line)) => dispatch_command(&line, &router_handle).await,
        Ok(Signal::CtrlC) | Ok(Signal::CtrlD) => break,
        Err(e) => eprintln!("CLI error: {e}"),
    }
}
```

`RouterCompleter` implements `Completer` by parsing the partial line into command tokens and
returning valid next-token completions from a command tree. This is ~100 lines of tree-walking
code — no additional framework needed.

### 2. Config Persistence (`src/config/persistence.rs`) — NEW FILE

Two functions cover save/load/diff:

```rust
pub fn save_config(config: &RouterConfig, path: &Path) -> anyhow::Result<()>;
pub fn load_config(path: &Path) -> anyhow::Result<RouterConfig>;
pub fn diff_configs(running: &RouterConfig, startup: &RouterConfig) -> String;
```

`save_config`: Serialize `RouterConfig` to TOML string via `toml::to_string_pretty()` (the
existing `toml` 0.8 crate), then write atomically (write to `.tmp`, rename). `toml_edit` is
only needed if we want to preserve operator comments during save; for v2.2, `toml::to_string_pretty()`
is sufficient because config is always machine-generated on save. Defer `toml_edit` to a future
milestone if comment preservation becomes a requirement.

**Revised assessment:** `toml_edit` is NOT needed for v2.2. The save path generates fresh TOML
from the in-memory struct — there are no comments to preserve. The `toml` 0.8 crate already in
`Cargo.toml` handles both load and save. Remove `toml_edit` from new dependencies.

`diff_configs`: Serialize both configs to TOML strings, then use `similar::TextDiff::from_lines()`
to produce a unified diff string for display.

### 3. BFD (`src/bfd/`) — NEW MODULE

The BFD module contains:

- `packet.rs`: 24-byte control packet encode/decode (hand-written, ~80 lines, mirrors the BGP
  codec pattern already established in `bgp/wire.rs`)
- `session.rs`: Per-session state machine (Down/Init/Up/AdminDown) as a `tokio::task`
- `manager.rs`: `BfdManager` actor managing multiple sessions, receiving `BfdCommand` messages
  from `PeerManager` via `mpsc`

BGP integration: `PeerManager` creates a BFD session when a peer is configured with `bfd: true`.
`BfdManager` sends `PeerDown` / `PeerUp` events back to `PeerManager` when session state changes.
`PeerManager` responds to `PeerDown` by triggering a BGP `NOTIFICATION` + session close (same
as if TCP dropped), giving sub-second failure detection instead of the 90-second hold timer.

### 4. `Cargo.toml` changes

```toml
# New additions to [dependencies]
reedline = "0.46"
similar = "2.7"
```

`toml_edit` is not needed (see §2 above — `toml` 0.8 already handles save).

---

## What NOT to Add

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| `rustyline` | readline-compatible but designed for REPL-style flat completion. No graphical menu, no structured completion tree. Would need significant wrapping to produce Cisco-style hierarchical `show bgp neighbors <tab>` behavior. Less actively maintained API for this use case (17.0.2, Oct 2025). | `reedline` 0.46 — native tree-complete support via the `Completer` trait |
| `clap-repl` / `reedline-repl-rs` | Wraps reedline in a REPL framework that assumes clap-defined commands. Adds indirection without value — our command dispatch is stateful (needs live router handle). Better to implement `Completer` directly against our own command tree. | Raw `reedline` with a custom `RouterCompleter` |
| `config-rs` / `figment` | General-purpose config layering crates. The project already has a working `toml` + `serde` config pipeline. Adding a layering framework would require migrating the entire config load path. | `toml` 0.8 (already installed) + `similar` for diff |
| `toml_edit` | Not needed for v2.2. Save path generates fresh TOML from struct; operator comments in hand-written config files are not preserved by any save operation anyway. `toml` 0.8 handles round-trip for machine-generated files. | `toml` 0.8 (already installed) |
| Third-party BFD crate | None exists. The `bfd` crate on crates.io is an empty placeholder. | Implement from scratch with tokio UDP — ~400 lines |
| Demand mode BFD | RFC 5880 §6.6. Requires the peer to also support demand mode; no production routers default to it. FRR and BIRD both use asynchronous mode. | Asynchronous mode only |
| BFD Echo mode | Requires the peer to loop back packets through the forwarding plane. Adds complexity, rarely used for BGP sessions. | Control plane BFD only (port 3784) |
| Multihop BFD (RFC 5883) | Port 4784, TTL < 254. BGP eBGP peers are single-hop in the lab topology. | Single-hop BFD (RFC 5881) — TTL=255, port 3784 |
| SHA1/MD5 BFD auth (RFC 5880 §6.7) | Adds state machine complexity. FRR/BIRD interop for BGP-facing sessions does not require BFD auth in lab environments. | Skip for v2.2; defer if needed |

---

## Alternatives Considered

| Recommended | Alternative | When to Use Alternative |
|-------------|-------------|------------------------|
| `reedline` 0.46 | `rustyline` 17.0.2 | If building a simple REPL with flat command completion (e.g., a Python-style shell). `rustyline` has more downloads (2.4M/month vs 120K) but the extra users are mostly REPL authors, not network CLI authors. For a Cisco-style hierarchical CLI, `reedline`'s native `Completer` trait and selection menus are a better fit. |
| `similar` 2.7 for text diff | `pretty_assertions` | `pretty_assertions` is for test assertion output only. `similar` produces diff strings you can display to the operator — it's the right tool for `show diff`. |
| tokio UDP socket for BFD | `tokio-uring` | `tokio-uring` requires Linux 5.1+ io_uring and an unstable Rust feature. BFD's packet rate is low (one packet every 300ms per session); standard epoll-based tokio UDP is more than sufficient. |
| Implement BFD from scratch | Any BFD crate | Only applicable if a maintained BFD crate ships before v2.2 development starts. As of March 2026, no such crate exists. |

---

## Version Compatibility

| Package | Compatible With | Notes |
|---------|-----------------|-------|
| `reedline` 0.46 | `tokio` 1 | reedline's `read_line()` is synchronous; run in `tokio::task::spawn_blocking` to avoid blocking the async runtime |
| `similar` 2.7 | standalone (no dependencies) | No integration concerns |
| `tokio::net::UdpSocket` | `socket2` 0.6 | Create socket with `socket2`, set TTL=255 + SO_REUSEADDR, convert to std, then `tokio::net::UdpSocket::from_std()` — this is the same pattern used for TCP-MD5 in `tcp_md5.rs` |

---

## Cargo.toml Changes

```toml
# Add to [dependencies]
reedline = "0.46"
similar = "2.7"
```

No version bumps to existing crates. No new dev-dependencies.

---

## Sources

- [reedline 0.46 docs.rs](https://docs.rs/reedline/latest/reedline/) — Completer trait signature, DefaultCompleter, Reedline builder API (HIGH confidence)
- [reedline lib.rs](https://lib.rs/crates/reedline) — Version 0.46.0 released 2026-02-28 confirmed (HIGH confidence)
- [rustyline lib.rs](https://lib.rs/crates/rustyline) — Version 17.0.2 released 2025-10-04 confirmed (HIGH confidence)
- [similar 2.7 docs.rs](https://docs.rs/similar/latest/similar/) — TextDiff::from_lines API confirmed (HIGH confidence)
- [similar lib.rs](https://lib.rs/crates/similar) — Version 2.7.0 released January 2025 confirmed (HIGH confidence)
- [toml_edit lib.rs](https://lib.rs/crates/toml_edit) — Version 0.25.5 released 2026-03-17 (HIGH confidence — not added to deps, documented for awareness)
- [RFC 5880](https://datatracker.ietf.org/doc/html/rfc5880) — BFD packet format, state machine, timer negotiation (HIGH confidence — primary spec)
- [RFC 5881](https://www.rfc-editor.org/rfc/rfc5881) — UDP port 3784, TTL=255, source port 49152–65535 requirements (HIGH confidence — primary spec)
- [FRR BFD docs](https://docs.frrouting.org/en/latest/bfd.html) — BGP-BFD integration, `neighbor X bfd` config pattern, detect-multiplier/receive-interval defaults (HIGH confidence)
- crates.io search for `bfd` — confirmed no usable BFD implementation exists in Rust ecosystem as of March 2026 (HIGH confidence)

---

*Stack research for: v2.2 CLI, config persistence, and BFD additions to OpenRouter*
*Researched: 2026-03-23*
