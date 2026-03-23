# Architecture Research

**Domain:** Interactive CLI, config persistence, and BFD integration for an existing Rust BGP router
**Researched:** 2026-03-23
**Confidence:** HIGH — based on direct source code analysis of the existing codebase plus RFC 5880/5881 specifications

---

## Existing System Overview (v2.1 Baseline)

```
┌─────────────────────────────────────────────────────────────────────┐
│                        Management Layer                              │
│  ┌──────────────────┐        ┌────────────────────────────────────┐  │
│  │  gRPC Server     │        │  ManagementCommand channel         │  │
│  │  (tonic 0.14)    │───────►│  GetConfig / EditConfig /          │  │
│  │  [::]:50051      │        │  GetOperationalState / SoftReconfig│  │
│  └──────────────────┘        └──────────────────┬─────────────────┘  │
├──────────────────────────────────────────────────┼──────────────────-─┤
│                     Router Event Loop            │                    │
│  ┌───────────────────────────────────────────────▼─────────────────┐  │
│  │  Router::run() — single select! loop                             │  │
│  │  Owns: current_config (RouterConfig), peer_states HashMap        │  │
│  │  Relays: ManagementCommand → RibCommand | PeerCommand            │  │
│  └────────────────────┬────────────────────┬────────────────────────┘  │
├───────────────────────┼────────────────────┼───────────────────────────┤
│                  Actor Layer                │                           │
│  ┌────────────────────▼──────┐  ┌──────────▼──────────────────────┐    │
│  │  PeerManager              │  │  RibManager                     │    │
│  │  - TCP listeners (v4+v6)  │  │  - AdjRibIn/LocRib/AdjRibOut   │    │
│  │  - Per-peer FSM actors    │  │  - IPv4 + IPv6 parallel tables  │    │
│  │  - Collision resolution   │  │  - Policy evaluation            │    │
│  │  - TCP-MD5 auth           │  │  - GR state machine             │    │
│  │  PeerCommand channel      │  │  RibCommand channel (cap 64)    │    │
│  └────────────────────┬──────┘  └──────────┬─────────────────────-┘    │
│                       │                    │                            │
│               PeerEvent channel      FibCommand channels                │
├───────────────────────┼────────────────────┼───────────────────────────┤
│                  Infrastructure Layer       │                           │
│  ┌─────────────────────────────────────────▼───────────────────────┐    │
│  │  FibSyncTask (v4)  |  FibSyncTaskV6 — netlink kernel sync       │    │
│  └────────────────────────────────────────────────────────────────-┘    │
└──────────────────────────────────────────────────────────────────────-──┘
```

### Existing Component Responsibilities

| Component | Responsibility | Channel Interface |
|-----------|----------------|-------------------|
| `Router::run()` | Event coordinator; owns running config | `ManagementCommand` rx, `PeerEvent` rx |
| `PeerManager` | TCP accept/connect loop; spawns per-peer FSM tasks | `RibCommand` tx, `PeerEvent` tx |
| `session::peer_session_task` | Per-peer BGP FSM; sends updates to RIB directly | `PeerCommand` rx, `RibCommand` tx |
| `RibManager` | All three RIB tables; policy eval; GR state; FIB dispatch | `RibCommand` rx, `FibCommand` tx |
| `FibSyncTask` / `FibSyncTaskV6` | Netlink route programming | `FibCommand` rx |
| `ManagementServer` (gRPC) | Translates gRPC RPCs to `ManagementCommand` | `ManagementCommand` tx |
| `config::types::RouterConfig` | TOML-deserialized config struct; live copy in Router event loop | Passed by clone |

---

## v2.2 Integration Architecture

Three new features integrate with the existing system at different depths.

### 1. Interactive CLI

**What it is:** A Cisco/Junos-style REPL with tab completion, `show` commands, and config mode. Runs as an alternative control interface alongside the gRPC server.

**Integration approach:** The CLI is a new management client that sends commands through the existing `ManagementCommand` channel. It does NOT bypass the Router event loop — it reuses the exact same path as gRPC.

**Threading constraint:** `reedline` (v0.46+) uses a blocking `read_line()` call. Blocking Tokio's async executor threads is prohibited. The CLI must run on Tokio's dedicated blocking thread pool via `tokio::task::spawn_blocking`, communicating back to the async world through channel pairs.

**New component:** `src/cli/` module with:
- `CliRepl` struct wrapping `reedline::Reedline`
- Custom `Completer` impl for tree-structured command completion (e.g., `show bgp neighbors`, `show ip route`)
- `tokio::task::spawn_blocking` closure that owns `CliRepl` and runs the REPL loop
- Bridge: `mpsc::Sender<ManagementCommand>` (cloned from the existing channel) + per-request `oneshot` channels for replies
- `reedline::ExternalPrinter` handle passed to async tasks so BFD/BGP events print inline without garbling the prompt

**Data flow:**
```
spawn_blocking closure
    │
    reedline::read_line()  (blocks OS thread, not async executor)
    │
    parse command string
    │
    (oneshot_tx, oneshot_rx) = oneshot::channel()
    mgmt_tx.blocking_send(ManagementCommand::GetOperationalState { reply_tx: oneshot_tx })
    │
    (crosses mpsc channel to async world)
    │
    Router event loop handles command, sends reply via oneshot_tx
    │
    oneshot_rx.blocking_recv() in spawn_blocking closure
    │
    CLI formats and prints output
    │
    reedline redraws prompt
```

**Configuration mode:** CLI supports operational mode (`show` commands, read-only) and configuration mode (`configure terminal`). Config mode commands translate to `ManagementCommand::EditConfig`. `write memory` translates to `ManagementCommand::SaveConfig`.

### 2. Configuration Persistence

**What it is:** Save running config to disk (`startup-config`), load at startup, diff running vs startup.

**Integration approach:** Purely additive to the existing config layer. No actor changes required. The persistence logic lives in `src/config/persist.rs` and is called from two places:
- `Router::run()` when handling `ManagementCommand::SaveConfig` (new variant)
- CLI `write memory` / `copy running-config startup-config` command dispatch

**Key enabler:** Add `#[derive(serde::Serialize)]` to `RouterConfig` and all nested types. `toml::to_string_pretty(&config)` then produces correct round-trippable TOML with zero manual field work. `RouterConfig` already derives `Deserialize` so parsing continues unchanged.

**Data flow for save:**
```
CLI "write memory"
    │
    ManagementCommand::SaveConfig { reply_tx }
    │
    Router event loop: toml::to_string_pretty(&current_config)
    │
    config::persist::atomic_write(startup_path, &toml_str)
      (writes to .tmp file then std::fs::rename — prevents partial write)
    │
    reply_tx.send(Ok(startup_path))
    │
    CLI prints "Saved to /etc/openrouter/startup.toml"
```

**Data flow for diff:**
```
CLI "show diff"
    │
    ManagementCommand::DiffConfig { reply_tx }
    │
    Router event loop:
      startup = config::persist::load_startup_config(startup_path)
      diff = config::persist::diff_configs(&current_config, &startup)
    │
    reply_tx.send(diff)
    │
    CLI renders added/removed/changed peers and policy entries
```

**Startup load:** `main.rs` already reads `--config` TOML at launch. Add `--startup-config` flag (defaults to `startup.toml` in the same directory). If `startup.toml` exists, it becomes the boot config. The `--config` flag becomes the running-config override path.

**New `ManagementCommand` variants:**
```rust
SaveConfig { reply_tx: oneshot::Sender<Result<PathBuf, String>> },
ShowRunningConfig { reply_tx: oneshot::Sender<String> },
DiffConfig { reply_tx: oneshot::Sender<Vec<ConfigDiff>> },
```

### 3. BFD (RFC 5880 / RFC 5881 Single-Hop)

**What it is:** A new protocol actor managing BFD sessions over UDP port 3784. When a BFD session detects link failure, it notifies the Router event loop to bring down the corresponding BGP session faster than the BGP hold timer would.

**Integration approach:** `BfdManager` is an independent actor with its own channel. The Router event loop is the integration point correlating BFD events with BGP peer identities.

**New component:** `src/bfd/` module:
- `bfd::packet` — RFC 5880 §4.1 codec (24-byte fixed header; parse/encode)
- `bfd::session` — per-session state machine (AdminDown/Down/Init/Up) with timer state
- `bfd::manager::BfdManager` — actor; IPv4 UDP socket :3784; IPv6 UDP socket :3784; timer management

**BFD state machine (RFC 5880 §6.8.6):**

```
AdminDown ◄──── administrative action
    ↕
  Down ──── recv Init ──────────────► Up
    │                                 │
    └── recv non-Up ──► Init ─────────┘
                         │
                    recv Init/Up → Up
```

Detection timeout in Up state → transition to Down.
TX interval floor: 1 second when session not Up (RFC 5880 §6.8.3).
Apply 0-25% jitter to all TX intervals to prevent synchronization.

**BfdManager actor internals:**

```
BfdManager::run()  (tokio task)
    │
    ├── UdpSocket v4 bound to 0.0.0.0:3784 + UdpSocket v6 [::]:3784 (IPV6_V6ONLY)
    │       recv_from() loop → demultiplex on Your Discriminator (local session lookup)
    │
    ├── sessions: HashMap<SocketAddr, BfdSession>
    │       BfdSession { local_discr, remote_discr, state, timers, negotiated_tx_us, negotiated_rx_us }
    │
    ├── TX timer per session: tokio::time::interval at negotiated interval
    │       sends BFD Control packet reflecting current state
    │
    ├── Detection timer per session: tokio::time::sleep
    │       expires = DetectMult × max(remote_desired_tx, local_required_rx)
    │       on expiry: transition to Down, emit BfdEvent::SessionDown
    │
    └── BfdCommand rx channel:
            AddSession { peer_addr, desired_min_tx_us, required_min_rx_us, detect_mult }
            RemoveSession { peer_addr }
            GetSessionState { peer_addr, reply_tx }
```

**BFD→BGP notification path:**

```
BfdManager: detection timer fires
    │
    BfdSession: state Up → Down
    │
    bfd_event_tx.send(BfdEvent::SessionDown { peer_addr })
    │
    Router event loop select! arm:
        1. rib_tx.send(RibCommand::PeerDown { peer, reason: SessionDownReason::BfdDown })
           (RibManager flushes routes; GR stale retention if peer is GR-capable)
        2. peer sessions map lookup → peer_cmd_tx.send(PeerCommand::Shutdown)
           (BGP FSM sends NOTIFICATION Cease, tears down TCP)
        3. bfd_tx.send(BfdCommand::RemoveSession { peer_addr })
```

**BFD session lifecycle tied to BGP:**

```
PeerEvent::SessionEstablished arrives in Router event loop
    │
    if peer_config.bfd_enabled:
        bfd_tx.send(BfdCommand::AddSession { peer_addr, timers from peer_config })

PeerEvent::SessionDown arrives (for any reason other than BFD)
    │
    bfd_tx.send(BfdCommand::RemoveSession { peer_addr })
```

**Config fields added to `PeerConfig`:**
```rust
#[serde(default)]
pub bfd_enabled: bool,
/// Desired minimum TX interval in milliseconds. None = 300ms default.
#[serde(default)]
pub bfd_min_tx_ms: Option<u64>,
/// Required minimum RX interval in milliseconds. None = 300ms default.
#[serde(default)]
pub bfd_min_rx_ms: Option<u64>,
/// Detection multiplier. None = 3 default.
#[serde(default)]
pub bfd_detect_mult: Option<u8>,
```

**Linux socket requirements (RFC 5881 §5):** Set `IP_TTL=255` / `IPV6_UNICAST_HOPS=255` on the UDP socket and validate TTL=255 on received packets. Tokio's `UdpSocket` exposes `set_ttl()` and `ttl()`. The `IP_RECVTTL` socket option is needed to read TTL from received packets on Linux.

---

## Updated System Overview (v2.2 Target)

```
┌──────────────────────────────────────────────────────────────────────────┐
│                          Management Layer                                 │
│  ┌──────────────────┐  ┌──────────────────────────────────────────────┐   │
│  │  gRPC Server     │  │  CLI (spawn_blocking thread)                 │   │
│  │  tonic [::]:50051│  │  reedline REPL + custom Completer            │   │
│  └────────┬─────────┘  └──────────────────┬─────────────────────────-┘   │
│           │  ManagementCommand channel     │                              │
├───────────┴────────────────────────────────┴─────────────────────────────┤
│                          Router Event Loop                                │
│  ┌────────────────────────────────────────────────────────────────────┐   │
│  │  select! on: PeerEvent | ManagementCommand | BfdEvent              │   │
│  │  Owns: current_config, peer_states, startup_config_path            │   │
│  └────────┬──────────────────┬──────────────────┬──────────────────-──┘   │
├───────────┼──────────────────┼──────────────────┼────────────────────────┤
│           ▼                  ▼                  ▼                         │
│  ┌────────────────┐  ┌──────────────┐  ┌──────────────────────────────┐   │
│  │  PeerManager   │  │  RibManager  │  │  BfdManager  (NEW)           │   │
│  │  (unchanged)   │  │  (unchanged) │  │  UDP :3784 v4+v6             │   │
│  └────────┬───────┘  └──────┬───────┘  │  Per-session FSM + timers   │   │
│           │                 │          └──────────────────────────────┘   │
│     FibSyncTask(v4/v6) ─────┘                                            │
└──────────────────────────────────────────────────────────────────────────┘
```

---

## Component Boundaries — New vs Modified

| Component | Status | What Changes |
|-----------|--------|--------------|
| `src/bfd/` | **NEW** | BFD packet codec, session FSM, `BfdManager` actor |
| `src/cli/` | **NEW** | REPL, `reedline` integration, `Completer`, command dispatch |
| `src/config/persist.rs` | **NEW** | `save_startup_config()`, `load_startup_config()`, `diff_configs()`, `atomic_write()` |
| `src/config/types.rs` | **MODIFIED** | Add `#[derive(Serialize)]` to all config types; add BFD fields to `PeerConfig` |
| `src/management/commands.rs` | **MODIFIED** | Add `SaveConfig`, `ShowRunningConfig`, `DiffConfig` variants to `ManagementCommand` |
| `src/router.rs` | **MODIFIED** | Add `BfdEvent` arm to `select!`; send `BfdCommand::AddSession` on `SessionEstablished`; handle new `ManagementCommand` variants |
| `src/main.rs` | **MODIFIED** | `spawn_blocking` for CLI; wire CLI channel; add `--startup-config` flag |
| `src/bgp/fsm.rs` | **MODIFIED** | Add `SessionDownReason::BfdDown` variant |
| `src/peer_manager.rs` | **UNCHANGED** | No changes needed |
| `src/rib/manager.rs` | **UNCHANGED** | Existing `RibCommand::PeerDown` handles BFD-down same as any peer-down |

---

## Recommended Build Order

Dependencies drive the order:

**Phase 1: Config persistence** — Enable `#[derive(Serialize)]` on `RouterConfig` + all nested types. Implement `src/config/persist.rs`. Add `ManagementCommand::SaveConfig/ShowRunningConfig/DiffConfig`. Handle in `Router::run()`. Verifiable standalone: `write memory` saves TOML, `show diff` works.

**Phase 2: Interactive CLI** — Depends on `ManagementCommand` (existing) and the `SaveConfig` variant from Phase 1. Implement `src/cli/`. Wire `spawn_blocking` in `main.rs`. Does not depend on BFD.

**Phase 3: BFD** — Most complex. Depends on `PeerConfig` BFD fields (added in Phase 1 via Serialize work). Implement `src/bfd/` packet codec, session FSM, `BfdManager`. Wire `BfdEvent` into `Router::run()`. Use CLI from Phase 2 for `show bfd neighbors` observability during debugging.

---

## Module Structure for New Code

```
src/
├── bfd/
│   ├── mod.rs          # pub use; BfdEvent, BfdCommand enums; BfdSessionState
│   ├── packet.rs       # RFC 5880 §4.1 packet codec; BfdPacket struct; parse/encode
│   ├── session.rs      # BfdSession state machine; timer state; state transition logic
│   └── manager.rs      # BfdManager actor; UDP sockets; timer wheel; recv loop
├── cli/
│   ├── mod.rs          # pub fn spawn_cli_thread(tx: mpsc::Sender<ManagementCommand>)
│   ├── repl.rs         # CliRepl struct; reedline setup; command dispatch to ManagementCommand
│   └── completer.rs    # Custom Completer impl; command tree for tab completion
└── config/
    ├── mod.rs          # (existing — add persist submodule)
    ├── types.rs        # (existing — add Serialize derives, BFD fields to PeerConfig)
    └── persist.rs      # NEW: atomic_write, save_startup_config, load_startup_config, diff_configs
```

---

## Anti-Patterns to Avoid

### Anti-Pattern 1: BFD Owned by PeerManager

**What people do:** Put BFD session management inside `PeerManager` or `peer_session_task` because it's "close to BGP."

**Why it's wrong:** BFD is protocol-agnostic (RFC 5882 defines a generic client API). Coupling it to BGP reverses the dependency — BFD should notify BGP, not be controlled by it. Also prevents BFD reuse for OSPF/IS-IS in future milestones.

**Do this instead:** `BfdManager` is an independent actor. The Router event loop is the correlation point between BFD peer addresses and BGP session handles.

### Anti-Pattern 2: CLI Sends RibCommand Directly

**What people do:** Give the CLI a `mpsc::Sender<RibCommand>` for read queries (e.g., `show ip route`) to avoid going through the Router event loop.

**Why it's wrong:** `GetOperationalState` aggregates RIB data (from RibManager) AND session state (from Router's `peer_states` HashMap). Bypassing the Router event loop requires duplicating this aggregation logic.

**Do this instead:** All CLI queries go through `ManagementCommand`. The Router event loop already has the full picture.

### Anti-Pattern 3: Manual TOML Serialization

**What people do:** Build TOML strings by hand for config persistence.

**Why it's wrong:** `RouterConfig` has dozens of fields and deeply nested types. Manual construction diverges from struct definitions immediately.

**Do this instead:** Add `#[derive(serde::Serialize)]` everywhere. `toml::to_string_pretty(&config)` produces correct, round-trippable output.

### Anti-Pattern 4: BFD Timers in Router Event Loop

**What people do:** Drive BFD TX/detection timers from `Router::run()` select! arms.

**Why it's wrong:** BFD needs millisecond-granularity timers (300ms default TX interval). Putting them in the Router event loop makes that loop latency-sensitive and bloats select! with per-session timer arms.

**Do this instead:** `BfdManager` owns all BFD timers internally. It emits coarse `BfdEvent` (Up/Down) to Router only on state changes.

---

## Sources

- RFC 5880 (BFD core): https://www.rfc-editor.org/rfc/rfc5880.html — state machine, packet format, timer semantics, discriminator demultiplexing
- RFC 5881 (BFD single-hop): https://www.rfc-editor.org/rfc/rfc5881.html — UDP port 3784, TTL=255 enforcement
- reedline v0.46: https://docs.rs/reedline/latest/reedline/ — blocking `read_line()` API, `ExternalPrinter`, `Completer` trait
- FRR BFD docs: https://docs.frrouting.org/en/latest/bfd.html — BFD-BGP integration model (notification pattern)
- Tokio spawn_blocking: https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html — correct pattern for blocking CLI in async runtime
- Existing codebase (HIGH confidence): `src/router.rs`, `src/management/commands.rs`, `src/rib/manager.rs`, `src/session.rs`, `src/config/types.rs`, `src/peer_manager.rs`

---
*Architecture research for: OpenRouter v2.2 — CLI, config persistence, BFD*
*Researched: 2026-03-23*
