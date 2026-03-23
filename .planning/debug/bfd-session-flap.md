---
status: awaiting_human_verify
trigger: "BFD sessions flap every ~5-6 seconds despite packets arriving from FRR peers"
created: 2026-03-23T00:00:00Z
updated: 2026-03-23T00:01:00Z
---

## Current Focus

hypothesis: CONFIRMED. Three interconnected bugs form a self-perpetuating cycle:
  (1) discriminator-based demux silently drops packets when FRR sends with a stale your_discriminator after a session reset
  (2) handle_timers does not clear last_rx=None when detection fires, leaving a stale timestamp that could cause premature detection in Init state
  (3) AddPeer did not guard against duplicate calls (would reset discriminator, breaking all future discriminator lookups)

test: All three fixes applied, 517 tests pass.
expecting: Sessions stay Up after initial handshake. Detection timer fires only if FRR genuinely stops sending for >900ms.
next_action: Human verification in Containerlab topology.

## Symptoms

expected: BFD sessions stay Up after initial handshake with FRR peers (10.0.0.1, 10.0.0.5). Detection time is 900ms (3 * 300ms).
actual: Sessions go Up then Down every ~5-6 seconds. Log shows "BFD: detection timer expired for 10.0.0.x — session going DOWN" followed by recovery ~300ms later.
errors: "BFD: detection timer expired for 10.0.0.1 — session going DOWN" repeating periodically
reproduction: Deploy Containerlab topology with BFD-enabled FRR peers. Both BFD sessions flap.
started: Since Phase 25 BFD implementation. Three prior fixes did not resolve flapping.

## Eliminated

- hypothesis: TX packets not sending (select! recv_from winning race)
  evidence: Prior fix applied — explicit TX scheduling added before select!
  timestamp: 2026-03-23

- hypothesis: handle_timers using stale `now`
  evidence: Prior fix applied — now uses Instant::now() inside handle_timers
  timestamp: 2026-03-23

- hypothesis: last_rx not updated when Final bit set
  evidence: Prior fix applied — last_rx always updated in process_packet
  timestamp: 2026-03-23

- hypothesis: IPv4-mapped IPv6 address mismatch
  evidence: Socket is Domain::IPV4, so src.ip() returns IpAddr::V4. No mismatch possible.
  timestamp: 2026-03-23

- hypothesis: detection_time_us() arithmetic overflow
  evidence: 3 * 300_000 = 900_000 fits in u32 for typical FRR values. Verified.
  timestamp: 2026-03-23

- hypothesis: last_rx not set when state doesn't change in process_packet
  evidence: last_rx = Some(Instant::now()) is set unconditionally before the return, always reached for valid BFD packets.
  timestamp: 2026-03-23

- hypothesis: FRR interaction causes BFD to stop for >900ms independently of code
  evidence: While FRR behavior does contribute (see root cause), the discriminator demux fallback fix is the primary code fix needed. FRR standalone `bfd peer` should continue during BGP reconnect per `no shutdown` config.
  timestamp: 2026-03-23

## Evidence

- timestamp: 2026-03-23T00:00:00Z
  checked: manager.rs handle_timers (lines 333-379)
  found: Detection check fires before TX. Uses fresh Instant::now(). Guards: only fires for Up or Init state. last_rx must be None or stale by >detect_time.
  implication: Detection timer logic is structurally correct. Flap cause must be in why last_rx goes stale.

- timestamp: 2026-03-23T00:00:00Z
  checked: session.rs process_packet (lines 117-150)
  found: last_rx = Some(Instant::now()) is set on every call, after all state transitions, including when state doesn't change.
  implication: If process_packet is called, last_rx WILL be updated. Flap means process_packet is NOT being called for >900ms.

- timestamp: 2026-03-23T00:00:00Z
  checked: manager.rs handle_rx demux logic (lines 238-258)
  found: Two paths: (1) your_discriminator != 0 → find by local_discriminator; (2) your_discriminator == 0 → find by src_ip. "No session" warning when neither path finds a match. NO FALLBACK when path (1) fails.
  implication: If FRR's session resets and it sends a stale your_discriminator (one we no longer have), path (1) fails AND there's no fallback to path (2). Packet dropped, last_rx not updated.

- timestamp: 2026-03-23T00:00:00Z
  checked: investigation_context symptom
  found: "tcpdump showed incoming packets on eth2 from FRR but OpenRouter logged 'no session' warnings"
  implication: CONFIRMED that demux is failing for real arriving packets. This is why last_rx goes stale → detection fires.

- timestamp: 2026-03-23T00:00:00Z
  checked: handle_timers behavior when detection fires
  found: sess.state = Down but sess.last_rx NOT cleared. If session recovers to Init, last_rx from a previous cycle could be stale enough to trigger detection again immediately (edge case: if FRR sends packets infrequently or the gap between detection fire and first recovery packet exceeds detect_time).
  implication: Clearing last_rx=None on detection fire is RFC-correct and prevents edge-case double-fire.

- timestamp: 2026-03-23T00:00:00Z
  checked: AddPeer guard in handle_command
  found: No duplicate-add guard. If AddPeer called twice (e.g., via EditConfig race), session is replaced with a new discriminator. FRR has the old discriminator. All future discriminator lookups fail with "no session". This creates permanent demux failure.
  implication: Adding a duplicate guard prevents accidental discriminator rotation.

- timestamp: 2026-03-23T00:00:00Z
  checked: 5-6 second flap period
  found: peer_manager waits 5 seconds before retrying after session end (peer_manager.rs line 374). FRR's `timers connect 5` also gives 5 seconds. The flap cycle = BFD detection fire → BGP Cease → 5s reconnect → BFD re-establishes → detection fires if demux fails during re-establishment → cycle repeats.
  implication: The 5-6 second period is driven by the BGP reconnect timer, not BFD timing directly.

## Resolution

root_cause: The BFD demux in handle_rx uses a discriminator-based lookup (path A: your_discriminator != 0) with NO fallback to src_ip when the discriminator isn't found. When FRR's BFD session resets (due to BGP teardown from a prior BFD fire), FRR may briefly send packets with a stale or transitional your_discriminator. These packets fail the discriminator lookup and are silently dropped — last_rx is never updated. After 3 dropped packet intervals (3 * 300ms = 900ms), the detection timer fires. This triggers BGP Cease, which causes FRR's BGP to reconnect (5s timer), creating a perpetual 5-6 second cycle.

fix: Three changes to src/bfd/manager.rs:
  1. Discriminator demux fallback: when your_discriminator != 0 but no session found by discriminator, fall back to src_ip lookup with a warning log. This prevents "no session" drops when FRR sends with a transitional discriminator.
  2. Clear last_rx=None when detection fires (handle_timers): RFC-correct reset of the detection timer on Down transition. Prevents edge-case premature detection in Init state after recovery.
  3. AddPeer duplicate guard: if a session already exists for the address, ignore the duplicate AddPeer and log a warning. Prevents accidental discriminator rotation that would permanently break discriminator-based demux.

verification: All 517 unit tests pass (cargo test --lib). Awaiting human verification in Containerlab.

files_changed: [src/bfd/manager.rs]
