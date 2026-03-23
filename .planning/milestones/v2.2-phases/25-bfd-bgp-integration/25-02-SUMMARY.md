---
phase: 25-bfd-bgp-integration
plan: "02"
subsystem: bfd-integration
tags: [bfd, bgp, grpc, cli, containerlab, rfc5880]
dependency_graph:
  requires: ["25-01"]
  provides: ["BFD-BGP integration", "show bfd peers CLI", "GetBfdPeers gRPC"]
  affects: ["src/router.rs", "src/session.rs", "src/management/*", "proto/openrouter.proto", "src/bin/cli/*"]
tech_stack:
  added: []
  patterns: ["BFD-triggered BGP NOTIFICATION Cease subcode 10", "actor message routing via peer_cmd_txs map"]
key_files:
  created: []
  modified:
    - src/router.rs
    - src/session.rs
    - src/main.rs
    - src/management/commands.rs
    - src/management/server.rs
    - proto/openrouter.proto
    - src/bin/cli/display.rs
    - src/bin/cli/commands.rs
    - labs/frr/daemons
    - labs/frr/frr.conf
    - labs/openrouter.toml
decisions:
  - "BfdShutdown sends NOTIFICATION Cease subcode 10 then reports ManualStop reason (no new FSM variant needed)"
  - "peer_cmd_txs HashMap in Router tracks active session command senders for BFD-triggered teardowns"
  - "mod bfd added to src/main.rs (binary crate needs explicit module declaration)"
  - "BFD peer diff in EditConfig uses try_send to avoid blocking the management event loop"
metrics:
  duration_minutes: 35
  completed_date: "2026-03-23"
  tasks_completed: 1
  tasks_total: 2
  files_modified: 11
---

# Phase 25 Plan 02: BFD-BGP Integration Wiring Summary

**One-liner:** BFD-triggered BGP teardown via NOTIFICATION Cease subcode 10 with `show bfd peers` gRPC/CLI observability.

## What Was Built

Complete wiring of the BFD subsystem (from Plan 01) into the BGP session lifecycle:

1. **`src/session.rs`** — `PeerCommand::BfdShutdown` variant sends `NotificationMessage::bfd_down()` (error_code=6, subcode=10), shuts down TCP, and reports `SessionDown` to Router coordinator.

2. **`src/router.rs`** — `BfdManager` spawned after `PeerManager`. A `peer_cmd_txs: HashMap<IpAddr, Sender<PeerCommand>>` map is maintained from `SessionEstablished` events. `BfdEvent::Down` events trigger `PeerCommand::BfdShutdown` to the active session. `ManagementCommand::GetBfdPeers` proxied to `BfdCommand::GetPeers`. `EditConfig` diffs BFD peer additions/removals.

3. **`src/main.rs`** — Added `mod bfd` declaration so the binary crate can resolve `crate::bfd` paths used in `router.rs` and `management/commands.rs`.

4. **`src/management/commands.rs`** — Added `GetBfdPeers { reply_tx: oneshot::Sender<Vec<BfdPeerInfo>> }` variant.

5. **`proto/openrouter.proto`** — Added `GetBfdPeers` RPC, `GetBfdPeersRequest`, `GetBfdPeersResponse`, and `BfdPeerState` message with 9 fields (address, discriminators, state, timers, counters).

6. **`src/management/server.rs`** — Implemented `get_bfd_peers` handler following existing pattern.

7. **`src/bin/cli/display.rs`** — Replaced `format_bfd_stub()` with `format_bfd_peers(peers: &[BfdPeerState])` showing an 8-column table (Peer, LocalDisc, RemoteDisc, State, TX/RX ms, DetectMult, PktSent, PktRcvd).

8. **`src/bin/cli/commands.rs`** — `show bfd peers` calls `GetBfdPeers` gRPC and formats via `format_bfd_peers`.

9. **Lab configs** — `labs/frr/daemons`: `bfdd=yes`. `labs/frr/frr.conf`: BFD peer stanza + `neighbor 10.0.0.2 bfd`. `labs/openrouter.toml`: `bfd = true` on eBGP peers.

## Tasks

| Task | Name | Status | Commit |
|------|------|--------|--------|
| 1 | Router wiring, gRPC, CLI, and Containerlab config for BFD | Complete | 00aaf189 |
| 2 | Containerlab BFD validation against FRR | Awaiting human validation | — |

## Verification

- `cargo build` — PASS
- `cargo test --lib` — 517 tests PASS
- `cargo test` — all tests PASS (517 lib + 43 CLI + 1 integration)
- Containerlab validation — awaiting Task 2 checkpoint

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added `mod bfd` to `src/main.rs`**
- **Found during:** Task 1 compilation
- **Issue:** The `src/main.rs` binary uses inline `mod` declarations rather than the library crate. `router.rs` and `management/commands.rs` use `crate::bfd::...` which requires `mod bfd` in the binary's crate root.
- **Fix:** Added `mod bfd;` to `src/main.rs` alongside the other module declarations.
- **Files modified:** `src/main.rs`
- **Commit:** 00aaf189

**2. [Rule 1 - Bug] SessionDownReason::NotificationSent doesn't exist**
- **Found during:** Task 1 implementation
- **Issue:** Plan specified `SessionDownReason::NotificationSent` but this variant doesn't exist in the FSM enum.
- **Fix:** Used `SessionDownReason::ManualStop` which correctly represents a local-initiated teardown. RibManager treats ManualStop the same as other non-graceful teardowns.
- **Files modified:** `src/session.rs`
- **Commit:** 00aaf189

## Self-Check: PASSED

All 11 modified files exist. Commit 00aaf189 verified in git log. Build and all tests pass.
