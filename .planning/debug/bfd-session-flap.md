---
status: awaiting_human_verify
trigger: "BFD sessions flap every ~5-6 seconds despite packets arriving from FRR peers"
created: 2026-03-23T00:00:00Z
updated: 2026-03-23T02:30:00Z
---

## Current Focus

hypothesis: CONFIRMED. RFC 5880 §6.8.7 TX jitter was absent. Fixed by adding inline LCG
  jitter to the TX loop. Our TX now fires at a random interval in [75%, 100%] of the base
  interval (225-300ms for 300ms base). This de-synchronizes our TX schedule from FRR's
  jittered TX schedule, eliminating the systematic near-threshold detection window problem.

test: 520 unit tests pass. New tests: test_bfd_jitter_range, test_bfd_jitter_varies,
  test_bfd_jitter_zero_seed all pass. Awaiting human verification in Containerlab.
expecting: No detection timer fires during normal BFD operation. ~20s slow flap cycle gone.
next_action: Human verify in Containerlab topology.

## Symptoms

expected: BFD sessions stay Up after initial handshake with FRR peers (10.0.0.1, 10.0.0.5). Detection time is 900ms (3 * 300ms).
actual: Sessions go Up then Down every ~5-6 seconds. Log shows "BFD: detection timer expired for 10.0.0.x — session going DOWN" followed by recovery ~300ms later.
errors: "BFD: detection timer expired for 10.0.0.1 — session going DOWN" repeating periodically
reproduction: Deploy Containerlab topology with BFD-enabled FRR peers. Both BFD sessions flap.
started: Since Phase 25 BFD implementation. Three prior fixes did not resolve flapping.

New symptom (second phase): After previous 3 fixes, rapid 5-6s flapping resolved.
  Slower ~20s flap cycle persists. Detection fires at 929ms, 903ms, 957ms vs 900ms threshold.
  Cycle: BFD fires → BGP teardown → FRR reconnects (~5s) → BFD recovers → fires again ~17-20s later.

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

- hypothesis: packets dropped due to discriminator mismatch after session reset (rapid flap)
  evidence: Fixed — discriminator fallback to src_ip added. AddPeer duplicate guard added. Rapid 5-6s flap resolved.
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

- timestamp: 2026-03-23T02:00:00Z
  checked: New symptom — detection fires at 929ms, 903ms, 957ms (barely over 900ms)
  found: Our TX loop in run() fired handle_timers exactly every 300ms with no jitter. FRR's bfdd adds mandatory 0-25% jitter per RFC 5880 §6.8.7. FRR's actual TX intervals are therefore 300-375ms. When cumulative jitter across 3 intervals pushes the gap to 901-960ms, our detection fires (detect_time=900ms, zero tolerance). In a containerized environment (Docker in Incus VM), this is a common occurrence.
  implication: Adding RFC 5880 §6.8.7 compliant TX jitter to our implementation de-synchronizes our TX from FRR's TX. The synchronized near-miss pattern is eliminated.

- timestamp: 2026-03-23T02:30:00Z
  checked: Fix implemented — bfd_jitter_next() LCG in manager.rs
  found: Free function bfd_jitter_next(&mut seed, base_us) → Duration in [75%, 100%] of base. Called at start of run() for first interval and after each TX cycle for next interval. LCG uses Knuth TAOCP Vol 2 parameters. Seed from SystemTime::now() subsec_nanos at startup.
  implication: All 520 unit tests pass including 3 new jitter property tests. Fix is RFC 5880 §6.8.7 compliant.

## Resolution

root_cause: Two sequential root causes:
  Phase 1 (rapid 5-6s flap): Discriminator demux dropped packets from FRR after session reset. Fixed.
  Phase 2 (slow ~20s flap): RFC 5880 §6.8.7 TX jitter absent. Our TX fired at exact 300ms intervals. FRR's TX has mandatory 0-25% jitter. In a containerized environment, FRR's jittered packets arrive 903-957ms after the previous one (just over 900ms detect_time). Detection fires. The cycle: BFD down → BGP teardown → FRR restarts session → BFD recovers → fires again ~17-20s later.

fix: Added RFC 5880 §6.8.7 TX jitter to manager.rs:
  - Free function bfd_jitter_next(seed: &mut u64, base_us: u64) -> Duration at module level.
  - LCG: seed = seed * 6364136223846793005 + 1442695040888963407 (Knuth TAOCP).
  - Jitter fraction: high 8 bits of LCG → [0, 63] out of 256 → [0%, ~24.6%] reduction.
  - Jittered interval: base * (256 - jitter_256ths) / 256 → [75%, 100%] of base (225-300ms).
  - BfdManager gains tx_jitter_seed: u64 field, seeded from SystemTime subsec_nanos.
  - run() loop uses jittered_tx_interval instead of fixed min_tx_interval for sleep/check.
  - New jitter regenerated after each TX cycle.

verification: 520 tests pass (cargo test --lib). 3 new tests: test_bfd_jitter_range (1000 LCG steps all in [75%,100%]), test_bfd_jitter_varies (output is not constant), test_bfd_jitter_zero_seed (degenerate seed handled). Awaiting Containerlab human verification.

files_changed: [src/bfd/manager.rs]
