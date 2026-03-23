---
phase: 25
slug: bfd-bgp-integration
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-23
---

# Phase 25 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib bfd` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~5 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib bfd`
- **After each wave:** Run `cargo test` (full suite)

---

## Wave 0 Gaps

| Gap | File | What's missing | Blocks |
|-----|------|---------------|--------|
| BFD module declaration | src/lib.rs | `pub mod bfd;` | All BFD tests |
| BFD packet codec | src/bfd/packet.rs | Encode/decode functions + tests | Session state machine |
| PeerConfig bfd field | src/config/types.rs | `pub bfd: bool` with serde | Config loading |
| NotificationMessage::bfd_down | src/bgp/messages.rs | Cease subcode 10 constructor | BGP teardown |

---

## Requirements → Test Map

| Requirement | Test | Type | Location |
|-------------|------|------|----------|
| BFD-01 | BFD state machine transitions (AdminDown→Down→Init→Up) | Unit | src/bfd/session.rs |
| BFD-01 | BFD packet encode/decode round-trip | Unit | src/bfd/packet.rs |
| BFD-02 | Timer negotiation (agreed TX = max(local, remote)) | Unit | src/bfd/session.rs |
| BFD-03 | PeerConfig bfd field deserializes | Unit | src/config/types.rs |
| BFD-04 | NotificationMessage::bfd_down() produces subcode 10 | Unit | src/bgp/messages.rs |
| BFD-05 | FRR interop: BFD sessions Up, link failure → BGP teardown | Integration | Containerlab |
