---
phase: 10-attribute-completeness
plan: "01"
subsystem: bgp-attribute-parsing
tags: [bgp, rfc4271, attributes, unknown-attrs, partial-bit, atomic-aggregate, aggregator, tdd]
dependency_graph:
  requires: []
  provides: [unknown-attr-forwarding, partial-bit-forwarding, atomic-aggregate-passthrough, aggregator-passthrough]
  affects: [bgp-update-parsing, rib-outbound]
tech_stack:
  added: []
  patterns: [TDD red-green, RFC 4271 §5.1.8 compliant unknown attr handling]
key_files:
  created: []
  modified:
    - src/bgp/update.rs
    - src/rib/manager.rs
decisions:
  - "Option<PathAttribute> match arm pattern used instead of early return for silent discard — cleaner than alternative of post-match filtering"
  - "ATTR-06 (AtomicAggregate) and ATTR-07 (Aggregator) were already correctly implemented — plan correctly required test coverage only"
metrics:
  duration: "161s"
  completed_date: "2026-03-20"
  tasks_completed: 2
  files_modified: 2
---

# Phase 10 Plan 01: Unknown Attribute RFC 4271 Compliance Summary

Fixed unknown optional-transitive attribute forwarding (PARTIAL bit) and added ATOMIC_AGGREGATE/AGGREGATOR pass-through test coverage.

## Tasks Completed

| Task | Name | Commit | Key Files |
|------|------|--------|-----------|
| 1 (RED) | Failing tests for unknown attr dispatch | 5972000 | src/bgp/update.rs |
| 1 (GREEN) | Fix unknown attr dispatch — RFC 4271 §5.1.8 | 735ad02 | src/bgp/update.rs |
| 2 | ATOMIC_AGGREGATE and AGGREGATOR pass-through tests | 30025f9 | src/rib/manager.rs |

## What Was Built

**Task 1 — src/bgp/update.rs:**

The `_ =>` dispatch arm in `parse_update()` previously returned `Err(TreatAsWithdraw)` for ALL unknown optional-transitive attributes — an RFC 4271 §5.1.8 violation that breaks interop with any peer advertising unrecognized attributes.

Fix: Restructured the TLV match to produce `Option<PathAttribute>` and replaced the broken arm with:
- Unknown optional-transitive: forward as `PathAttribute::Unknown` with `flags_byte | AttrFlags::PARTIAL.bits()`
- Unknown optional-non-transitive: discard silently (`None`)
- Unknown well-known (non-optional): `TreatAsWithdraw` (unchanged)

Five tests added:
- `unknown_optional_transitive_forwarded` — parses to `Ok` with PARTIAL bit set
- `partial_bit_set_on_forwarded` — 0xC0 becomes 0xE0, idempotent for pre-set PARTIAL
- `unknown_optional_non_transitive_silently_skipped` — parse succeeds, unknown not in attrs
- `unknown_well_known_returns_treat_as_withdraw` — non-optional unknown triggers error
- `unknown_optional_transitive_round_trip` — Unknown attr survives encode/parse cycle

**Task 2 — src/rib/manager.rs:**

No production code changes needed — `apply_ebgp_outbound_attrs` and `apply_ibgp_outbound_attrs` already pass all non-stripped attributes through their default arms. Added 4 unit tests to lock this behavior:
- `atomic_aggregate_passes_through` — eBGP outbound
- `aggregator_passes_through` — eBGP outbound
- `atomic_aggregate_passes_through_ibgp` — iBGP outbound
- `aggregator_passes_through_ibgp` — iBGP outbound

## Requirements Addressed

- ATTR-01: Unknown optional-transitive forwarded with PARTIAL bit (was TreatAsWithdraw)
- ATTR-06: AtomicAggregate passes through outbound (tests added)
- ATTR-07: Aggregator passes through outbound (tests added)
- ATTR-08: PARTIAL bit set on forwarded unknown attrs

## Verification

```
cargo test -p openrouter bgp::update  → 22 passed
cargo test -p openrouter manager      → 63 passed
```

## Deviations from Plan

None — plan executed exactly as written.

## Self-Check: PASSED

Files exist:
- src/bgp/update.rs — modified
- src/rib/manager.rs — modified

Commits exist:
- 5972000 — test RED phase
- 735ad02 — feat GREEN phase
- 30025f9 — test Task 2
