# Phase 16: GR and Auth Observability - Context

**Gathered:** 2026-03-21
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase exposes per-peer GR state and TCP-MD5 authentication status via gRPC GetOperationalState. All underlying state already exists from Phases 13-15 — this phase adds proto fields and populates them from existing data structures.

</domain>

<decisions>
## Implementation Decisions

### Proto Schema Design
- Add flat fields to existing `OperationalState` message in `proto/openrouter.proto`:
  - `stale_route_count` (uint32) — count of stale routes from this peer
  - `stalepath_timer_remaining` (uint32, seconds) — time remaining on stalepath timer, 0 if not active
  - `gr_state` (string) — one of "not_capable", "normal", "stale_retention", "converged"
  - `selection_deferral_time` (uint64) — configured Selection Deferral Timer value (closes Phase 15 GR-11 gap)
  - `tcp_md5_enabled` (bool) — whether this peer has TCP-MD5 authentication configured

### Testing Strategy
- Unit tests mocking OperationalState response with stale routes in RIB to verify field population
- Extend `run-tests-gr.sh` with gRPC queries using `grpcurl` to verify fields in live topology

### Claude's Discretion
No items deferred to Claude's discretion — all questions answered directly.

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `GetOperationalState` handler in `src/management/server.rs` — already returns per-peer state
- `gr_states` HashMap in `src/rib/manager.rs` — GrState per peer
- `stalepath_timers` HashMap in `src/rib/manager.rs` — active timer deadlines
- `adj_rib_in.stale_count_for_peer()` in `src/rib/adj_rib_in.rs` — stale route counting
- `PeerConfig.password` in `src/config/types.rs` — TCP-MD5 config

### Established Patterns
- Proto: add field to `OperationalState` message, regenerate, populate in server.rs handler
- Server: `GetOperationalState` already queries RibManager via channel for per-peer data

### Integration Points
- `proto/openrouter.proto` — add fields to OperationalState
- `src/management/server.rs` — populate new fields in GetOperationalState handler
- `src/rib/manager.rs` — expose GR state and stale counts via RibCommand response

</code_context>

<specifics>
## Specific Ideas

No specific requirements — straightforward proto extension and field population from existing state.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
