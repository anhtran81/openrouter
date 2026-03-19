# Phase 4: FIB and Packet Forwarding - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Program best-path routes from Loc-RIB into the Linux kernel FIB via Netlink (RTM_NEWROUTE/RTM_DELROUTE). Implement a FIB sync task as a separate Tokio actor that maintains a "last-pushed" snapshot and issues only necessary diffs. Validate next-hop reachability before FIB installation. Log FIB failures with reason. Verify end-to-end packet forwarding in Containerlab.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints from research:
- Use `rtnetlink` 0.20 crate for async Netlink communication (corrected from 0.14 per RESEARCH.md — 0.20 is current stable)
- FIB sync task as separate Tokio actor (singleton) — owns the Netlink handle
- Reconcile-based sync: maintain last-pushed FIB state, diff against current Loc-RIB, issue only necessary adds/deletes
- FIB behind a trait (`FibSink`) so tests can use `MockFib` — no real Netlink in unit tests
- Next-hop reachability validation before kernel installation
- Explicit logging of FIB installation failures with reason
- RibManager sends FIB updates to FIB sync task via channel after Loc-RIB changes

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/rib/manager.rs` — RibManager with Loc-RIB, already calls populate_adj_rib_out after changes
- `src/rib/types.rs` — Route struct, LocRib with best-path routes
- `src/bgp/attributes.rs` — PathAttribute::NextHop for next-hop extraction
- `src/config/types.rs` — RouterConfig for FIB-related config

### Established Patterns
- Tokio actor pattern (session task, RibManager)
- Channel-based inter-task communication (mpsc)
- Trait-based abstraction for testability

### Integration Points
- RibManager → FIB sync task via new channel (RibCommand or separate FibCommand)
- FIB sync task → kernel via rtnetlink
- Loc-RIB changes trigger FIB sync

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow rtnetlink crate patterns.

</specifics>

<deferred>
## Deferred Ideas

- ECMP / multipath FIB entries — v1.x
- FIB fast convergence on peer down — optimize later

</deferred>
