# Project Research Summary

**Project:** OpenRouter v2.2 — Interactive CLI, Config Persistence, BFD
**Domain:** Operational tooling and fast failure detection for an existing Rust BGP router
**Researched:** 2026-03-23
**Confidence:** HIGH

## Executive Summary

OpenRouter v2.2 adds three distinct capabilities to a production-quality Rust BGP router that already handles IPv4/IPv6 MP-BGP, policy evaluation, FIB sync, and gRPC management: an interactive Cisco-style CLI, durable configuration persistence, and RFC 5880 BFD for sub-second failure detection. Each of these is a well-understood domain with established patterns — FRR vtysh defines the CLI model, TOML+serde handles persistence, and BFD is a small, fixed-format protocol with a 4-state machine and two timers per session. The key challenge is not inventing solutions but wiring three independent features into the existing actor-based async architecture without disrupting the router's correctness or performance.

The recommended approach sequences the work by dependency: config persistence first (adds `Serialize` to the config types that CLI and BFD both need), then the interactive CLI (reuses the existing `ManagementCommand` channel, runs in `spawn_blocking` to avoid blocking the async runtime), then BFD (new independent actor with its own UDP sockets and per-session state machines, notifying the Router event loop on session state changes). No major refactoring of existing components is required — all three features are purely additive. PeerManager, RibManager, FibSyncTask, and the gRPC server are unchanged.

The top risks are all implementation-level traps, not design unknowns: blocking readline on the async runtime (silently kills BGP keepalives), non-atomic config writes (corrupts startup config on crash), BFD source port outside RFC 5881's required 49152–65535 range (FRR silently drops all packets, session never comes up), and BFD failure not wired to the BGP FSM (failure detected in under 1 second but BGP waits the full 90-second hold timer to tear down). All of these have clear prevention strategies and must be treated as hard requirements, not optional polish.

## Key Findings

### Recommended Stack

The existing stack handles 90% of v2.2 with no additions. Two new crates are required: `reedline` 0.46 (the NuShell line editor — provides a `Completer` trait for tree-structured tab completion, graphical selection menus, history, and Vi/Emacs keybindings, making it the correct fit for a Cisco-style hierarchical CLI over the simpler `rustyline`) and `similar` 2.7 (purpose-built text diff, used to produce unified diff output between running and startup config TOML strings). BFD requires no new crate — the `bfd` crate on crates.io is an empty placeholder and BFD must be implemented from scratch using existing `tokio::net::UdpSocket`, `tokio::time`, and `socket2` (already installed for TCP-MD5). Config persistence requires no new crate either — `toml` 0.8 (already installed) handles both load and save via `toml::to_string_pretty()`.

**Core technologies (new):**
- `reedline` 0.46 — interactive CLI with Cisco-style tab completion — more capable than rustyline for hierarchical command trees; native `Completer` trait; powers NuShell
- `similar` 2.7 — config diff display — purpose-built text diff library, dependency-free, correct tool for `show diff` output between TOML strings
- BFD from scratch (~400 lines) — RFC 5880/5881 asynchronous mode — no usable crate exists; tokio UDP + socket2 is sufficient for 300ms packet rates

**No version bumps to existing crates. No new dev-dependencies.**

See: [STACK.md](STACK.md)

### Expected Features

The v2.2 feature set is cleanly split into three tiers. Table-stakes features make the router operationally usable; differentiators add polish once P1 is stable; anti-features have explicit rationale for deferral.

**Must have for v2.2 launch (P1):**
- Config persistence: TOML load on startup, write/save to disk — foundation for all other features in this milestone
- Interactive CLI with `reedline`, tab completion, history: `show bgp summary`, `show bgp neighbors`, `show ip route`, `show running-config`, `show bfd peers`
- BFD session manager — RFC 5880 asynchronous mode, UDP port 3784, AdminDown/Down/Init/Up state machine, timer negotiation per RFC 5880 §6.8.7
- BGP-BFD integration — BFD Down triggers BGP NOTIFICATION Cease (RFC 9384 subcode 10); session tears down in under 1 second, not 90 seconds
- `neighbor X bfd` config option — per-peer BFD enable in TOML and CLI config
- Containerlab BFD validation against FRR

**Should have after P1 stabilizes (P2):**
- Config diff: running vs startup — shows what changed since last `write memory`
- `configure terminal` config mode — full modal CLI for making config changes without gRPC
- BFD per-peer timer profiles — named profile objects for tuning detection intervals per peer class
- `clear bgp neighbor X soft` via CLI — delegates to existing gRPC `SoftReconfigIn`

**Defer to v3+:**
- BFD echo mode — requires kernel forwarding plane integration; no benefit in a software router
- BFD multihop (RFC 5883) — no multi-hop topology to test yet
- BFD strict-mode (draft-ietf-idr-bgp-bfd-strict-mode) — IETF draft still in flux; FRR had bugs with it; blocks BGP FSM OpenConfirm→Established transition
- SSH CLI access — local access is fine for Containerlab lab use
- NETCONF/YANG — already planned as v3+ scope in PROJECT.md

See: [FEATURES.md](FEATURES.md)

### Architecture Approach

All three new features integrate into the existing actor architecture without restructuring it. The CLI is a new management client in `src/cli/` that runs in `tokio::task::spawn_blocking` and communicates with the Router event loop via the existing `ManagementCommand` channel (the same path used by gRPC). Config persistence lives in `src/config/persist.rs` with three functions (`save_startup_config`, `load_startup_config`, `diff_configs`), triggered by three new `ManagementCommand` variants. BFD is a new independent actor in `src/bfd/` — not owned by PeerManager, not coupled to BGP — that emits `BfdEvent::SessionDown { peer_addr }` which the Router event loop correlates to a BGP peer and triggers teardown via the existing `PeerCommand::Shutdown` path.

**Major new components:**
1. `src/bfd/` (NEW) — `BfdManager` actor with dual UDP sockets :3784 (IPv4 + IPv6 with `IPV6_V6ONLY`), per-session state machines (AdminDown/Down/Init/Up), TX timers with RFC-required 0–25% jitter, detection timers reset on each received packet; communicates via `BfdCommand`/`BfdEvent` channels
2. `src/cli/` (NEW) — `CliRepl` with reedline, custom `Completer` backed by an explicit `CommandNode` tree data structure, `spawn_blocking` execution, `ManagementCommand` dispatch via `blocking_send`/`blocking_recv`
3. `src/config/persist.rs` (NEW) — atomic config write (write to `.tmp` then `std::fs::rename`), load, diff using `similar`; add `#[derive(Serialize)]` to all `RouterConfig` types

**Modified components (minimal, additive only):**
- `src/config/types.rs` — add `Serialize` derive to all config types; add BFD fields to `PeerConfig` (`bfd_enabled`, `bfd_min_tx_ms`, `bfd_min_rx_ms`, `bfd_detect_mult`)
- `src/management/commands.rs` — add `SaveConfig`, `ShowRunningConfig`, `DiffConfig` variants to `ManagementCommand`
- `src/router.rs` — add `BfdEvent` arm to `select!`; wire BFD session lifecycle to `PeerEvent::SessionEstablished`/`SessionDown`
- `src/main.rs` — `spawn_blocking` for CLI; wire CLI channel; add `--startup-config` flag
- `src/bgp/fsm.rs` — add `SessionDownReason::BfdDown` variant

**Unchanged:** `src/peer_manager.rs`, `src/rib/manager.rs`, `src/fib/`, gRPC server.

See: [ARCHITECTURE.md](ARCHITECTURE.md)

### Critical Pitfalls

Ten pitfalls documented in PITFALLS.md. The five highest-impact ones that must be treated as hard constraints:

1. **Blocking readline on the async runtime** — Call `reedline::read_line()` only inside `tokio::task::spawn_blocking`; use `blocking_send`/`blocking_recv` for channel communication. Failure mode: BGP keepalives silently stop when the CLI is reading input, causing session drops that only appear under load.

2. **BFD source port outside RFC 5881 range or TTL not 255** — Bind BFD UDP socket to source port 49152–65535 using `socket2`; set TTL=255 before first send. FRR validates both and silently drops non-compliant packets — the session never comes up and there is no error message.

3. **BFD failure not wired to BGP FSM** — Define the `BfdEvent::SessionDown { peer_addr }` → `PeerCommand::Shutdown` path before writing any BFD session management code. Without this wiring, BFD detects failure in under 1 second but BGP waits the full hold timer (~90 seconds). This is the root cause of FRR issue #14266.

4. **Non-atomic config file write** — Use write-to-temp-file + `std::fs::rename`, never `std::fs::write` directly to the config path. A crash between truncation and write completion leaves a 0-byte startup config and the router cannot start.

5. **Runtime fields serialized into startup config** — Keep BFD session state (discriminators, timer state, packet counters) in a separate struct, never in `RouterConfig`. Audit every field with `#[serde(skip)]` when adding `Serialize` derive. A serialization test must verify that no runtime fields appear in the TOML output.

See: [PITFALLS.md](PITFALLS.md)

## Implications for Roadmap

Based on research, a 3-phase structure matches the dependency graph precisely. Config persistence is a prerequisite for CLI and BFD config fields. CLI depends on persistence for `write memory`. BFD is the most complex piece and benefits from CLI visibility during debugging. Each phase is independently verifiable before the next begins.

### Phase 1: Config Persistence Foundation

**Rationale:** Everything else depends on it. Adding `#[derive(Serialize)]` to `RouterConfig` and implementing atomic save/load is a prerequisite for (a) the CLI's `write memory` and `show running-config` commands, (b) the BFD config fields that must be serializable, and (c) config diff. It is also the lowest-risk phase — purely additive, no async complexity, no new protocols, only serde + toml patterns that are already in use.

**Delivers:** `write memory` persists running config to `startup.toml` atomically; `show running-config` returns current config; `show diff` shows running vs startup changes; config survives restart.

**Addresses:** Config persistence load/save (P1), `show running-config` (P1), config diff (P2 but free to build here), BFD config field schema in `PeerConfig`.

**Avoids:** Non-atomic write (temp+rename from day 1); runtime field contamination (audit `#[serde(skip)]` before adding `Serialize`); unstable diff output (sort ordered fields before serializing per PITFALLS.md pitfall 9).

**Research flag:** Standard patterns — well-documented serde + toml usage, established atomic-write idiom. No additional research needed.

### Phase 2: Interactive CLI

**Rationale:** Depends on Phase 1's new `ManagementCommand` variants (`SaveConfig`, `ShowRunningConfig`, `DiffConfig`) and the now-serializable config types. Does not depend on BFD. The CLI provides the observability tools (`show bfd peers`, `show bgp summary`) that will be essential when debugging Phase 3's BFD sessions — ship CLI before BFD so Phase 3 has a working diagnostic interface.

**Delivers:** `openrouter-cli` binary (or integrated mode) with tab completion, history, `?` help, `show bgp summary`, `show bgp neighbors`, `show ip route`, `show running-config`, `show bfd peers` (stub until Phase 3 populates it), `write memory`.

**Addresses:** Interactive CLI (P1), all show commands (P1), CLI-accessible config save (P1), `configure terminal` config mode (P2 follow-on).

**Avoids:** Readline blocking async runtime (spawn_blocking from the start, never from async context — Pitfall 1); unstructured match chain (define `CommandNode` tree data structure before any command dispatch — Pitfall 8); CLI bypassing Router event loop for RIB queries (route all queries through ManagementCommand — Architecture anti-pattern 2).

**Research flag:** Standard patterns — reedline Completer API is well-documented; spawn_blocking pattern is canonical for blocking I/O in tokio. No additional research needed.

### Phase 3: BFD + BGP Integration

**Rationale:** Most complex phase. Requires BFD config fields from Phase 1 (`bfd_enabled`, `bfd_min_tx_ms` etc. in `PeerConfig`). Benefits from CLI visibility from Phase 2 (`show bfd peers` output while debugging session state). Critically: the BFD-to-BGP notification path must be defined and tested before the BFD session state machine is implemented, to ensure the integration is correct from the start.

**Delivers:** RFC 5880 BFD session manager with asynchronous mode, AdminDown/Down/Init/Up FSM, timer negotiation with RFC-required 0–25% jitter; BGP sessions tear down within one detection interval (under 1 second at 300ms × detect-mult 3) when BFD detects a link failure; `neighbor X bfd` config option; `show bfd peers` fully populated with discriminators, state, timers, counters; Containerlab validation against FRR (`show bfd peers` Up, BGP teardown confirmed within detection time on simulated link failure).

**Addresses:** BFD session manager (P1), BGP-BFD integration (P1), `neighbor X bfd` config (P1), `show bfd peers` (P1), Containerlab BFD validation (P1). BFD timer profiles (P2 follow-on).

**Avoids:**
- BFD notification not wired: define `BfdEvent` interface first, test with mock before implementing sessions (Pitfall 6)
- Source port outside 49152–65535 and TTL != 255: socket setup is the first thing implemented in Phase 3, verified with a unit test before any FRR interop (Pitfall 10)
- Zero-discriminator demultiplexing: two-phase lookup — discriminator for established sessions, source IP for initial packets (Pitfall 4)
- Missing TX jitter: use `sleep` with per-packet random 0–25% offset, not `interval` (Pitfall 5)
- BFD three-way handshake wrong: implement from RFC 5880 §6.8.6 pseudocode verbatim; unit test all state transitions including that `Down → Up` direct transition is impossible (Pitfall 7)
- BFD state in `RouterConfig`: all session runtime state lives in `BfdManager`, never in the serialized config struct (Pitfall 2)

**Research flag:** Needs careful implementation attention — BFD has 10 distinct correctness requirements from RFC 5880/5881/5882. Use the "Looks Done But Isn't" checklist in PITFALLS.md as the acceptance gate before Phase 3 is closed. Each item on that checklist is a hard verification requirement, not an optional check.

### Phase Ordering Rationale

- **Dependency chain is strict:** `Serialize` derives in Phase 1 are needed by both the CLI (Phase 2 needs `ShowRunningConfig`) and BFD (Phase 3 needs BFD config fields to persist). The CLI channel infrastructure and `ManagementCommand` variants from Phase 1 and 2 are reused by Phase 3's `show bfd peers`. No phase can be reordered.
- **Risk is back-loaded by design:** Phases 1 and 2 use established patterns and are low-risk. Phase 3 holds all the RFC-level correctness requirements. Having full observability (CLI, config diff, `show bfd peers`) operational before tackling Phase 3 means every BFD state transition is visible during development and debugging.
- **Architecture boundary enforced from the start:** BFD as an independent actor (not owned by PeerManager) is explicit in the architecture research and must be established before any BFD code is written. The "BFD owned by PeerManager" anti-pattern from ARCHITECTURE.md is the most likely temptation during Phase 3 because it feels natural to put BFD "close to BGP."

### Research Flags

Phases with standard patterns (skip `research-phase` during planning):
- **Phase 1 (Config Persistence):** serde + toml + atomic write are all well-understood patterns with no ambiguity. ARCHITECTURE.md specifies the exact function signatures. No research needed.
- **Phase 2 (Interactive CLI):** reedline 0.46 Completer trait and spawn_blocking are well-documented. The `CommandNode` tree pattern is standard. No research needed.

Phases needing careful implementation attention (not a research gap):
- **Phase 3 (BFD):** All RFCs are available and unambiguous. The flag here is not a research gap — it is a reminder that the 10-item "Looks Done But Isn't" checklist in PITFALLS.md must be used as hard acceptance criteria. Each checklist item maps to a specific RFC requirement or FRR interop constraint.

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | All recommendations verified against crates.io and docs.rs. BFD from scratch confirmed by crates.io search showing only an empty placeholder crate. Both new crates (reedline 0.46, similar 2.7) have stable, documented APIs. |
| Features | HIGH | CLI patterns verified against FRR vtysh docs and Cisco/Junos design. BFD feature set verified against RFC 5880, 5881, 5882, 9384. Anti-features each have explicit RFC-grounded rationale for deferral. |
| Architecture | HIGH | Built from direct codebase analysis of all affected source files (router.rs, management/commands.rs, config/types.rs, peer_manager.rs, session.rs). All new components are additive. Existing unchanged component list confirmed by code inspection. |
| Pitfalls | HIGH | RFC text verified for all BFD-specific pitfalls. FRR issue tracker reviewed for real-world integration failures (issues #14266, #16186). Tokio spawn_blocking requirement verified against Tokio docs and Alice Ryhl's canonical reference on blocking in async context. |

**Overall confidence:** HIGH

### Gaps to Address

- **BFD TTL receive validation:** Linux `IP_RECVTTL` socket option is needed to read TTL from received packets and reject packets with TTL < 254 per RFC 5881 §5. Tokio's `UdpSocket` does not expose ancillary data natively — this may require using `socket2` for the receive path, similar to the TCP-MD5 pattern already in `tcp_md5.rs`. Flag for implementation spike at the start of Phase 3 socket setup.

- **`reedline` ExternalPrinter wiring:** The `ExternalPrinter` handle allows async BFD/BGP events to print inline without garbling the prompt. The API exists in reedline 0.46 but the exact wiring from an async task to the blocking reedline thread needs a working prototype. Low risk — the fallback is simply not printing inline async events in v2.2.

- **Config diff stability with any HashMap fields:** PITFALLS.md notes that TOML serialization order is nondeterministic for HashMap-backed fields. This must be confirmed or ruled out during Phase 1 by inspecting the actual `RouterConfig` struct fields. If any field uses `HashMap`, it must be sorted before serializing.

## Sources

### Primary (HIGH confidence)
- [RFC 5880 — BFD core](https://www.rfc-editor.org/rfc/rfc5880) — state machine, discriminator rules, jitter requirement, timer negotiation
- [RFC 5881 — BFD single-hop](https://www.rfc-editor.org/rfc/rfc5881) — UDP port 3784, source port 49152–65535, TTL=255
- [RFC 5882 — BFD generic application](https://www.rfc-editor.org/rfc/rfc5882) — BGP integration failure notification model
- [RFC 9384 — BGP Cease subcode for BFD Down](https://datatracker.ietf.org/doc/rfc9384/) — subcode 10 for clean teardown
- [reedline 0.46 docs.rs](https://docs.rs/reedline/latest/reedline/) — Completer trait, ExternalPrinter, Reedline builder API
- [similar 2.7 docs.rs](https://docs.rs/similar/latest/similar/) — TextDiff::from_lines API
- [FRR BFD documentation](https://docs.frrouting.org/en/latest/bfd.html) — show commands, BGP integration, profile support
- [Tokio spawn_blocking docs](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) — blocking thread pool pattern
- Existing codebase (src/router.rs, src/config/types.rs, src/management/commands.rs, src/peer_manager.rs, src/session.rs) — direct inspection confirming actor boundaries, channel types, and existing ManagementCommand variants

### Secondary (MEDIUM confidence)
- [FRR issue #14266](https://github.com/FRRouting/frr/issues/14266) — BFD session down not triggering BGP session down (real-world failure confirmation of Pitfall 6)
- [FRR issue #16186](https://github.com/FRRouting/frr/issues/16186) — BFD strict-mode bugs in FRR 8.x (rationale for deferring strict-mode to v3+)
- [Alice Ryhl — Async: What is blocking?](https://ryhl.io/blog/async-what-is-blocking/) — canonical reference for spawn_blocking requirement
- [bgpd-rs](https://github.com/thepacketgeek/bgpd-rs) — TOML config + SIGHUP reload pattern in a Rust BGP implementation

### Tertiary (LOW confidence)
- [draft-ietf-idr-bgp-bfd-strict-mode-16](https://datatracker.ietf.org/doc/draft-ietf-idr-bgp-bfd-strict-mode/) — strict mode behavior; IETF draft, not yet RFC, subject to change; explicitly deferred

---
*Research completed: 2026-03-23*
*Ready for roadmap: yes*
