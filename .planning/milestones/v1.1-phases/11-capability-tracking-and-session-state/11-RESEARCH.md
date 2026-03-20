# Phase 11: Capability Tracking and Session State - Research

**Researched:** 2026-03-20
**Domain:** BGP session capability negotiation, Rust async state management, gRPC protocol extension
**Confidence:** HIGH

## Summary

Phase 11 is a pure infrastructure phase with no ambiguous design choices — every behavior is mandated by RFC. The four requirements (SESS-04 through SESS-07) each map to a single, contained code change in a specific file. The codebase is already 70% of the way there: `PeerInfo.peer_is_4byte` was added in Phase 10, `Capability::RouteRefresh` is already parsed from OPEN messages, and `negotiated_hold_time` already flows through the FSM and `ReportSessionEstablished` action. The remaining work is plumbing: store one more field in `PeerInfo`, expose it via gRPC, thread a config value through to the retry loop, and add an `always_compare_med` flag to the decision process.

The `step_med` function in `decision/select.rs` currently skips MED comparison when routes come from different ASes (RFC 4271 default). Adding `always_compare_med` is a single conditional wrapping that guard. The connect-retry interval is currently hardcoded as `Duration::from_secs(30)` in `session.rs` line 156 — the fix is to read from `PeerConfig`. Route Refresh gating requires storing `peer_supports_route_refresh: bool` in `PeerInfo` and threading it to wherever `ROUTE-REFRESH` messages are sent (currently nowhere — that is Phase 12, but the gate must be in place by end of Phase 11 as a precondition).

**Primary recommendation:** Implement in four focused sub-tasks, one per requirement, in order: SESS-04 (expand PeerInfo), SESS-05 (gRPC hold time), SESS-06 (configurable connect-retry), SESS-07 (always-compare-med).

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None specified — all implementation choices are at Claude's discretion.

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. RFCs and protocol conventions define behavior:
- Per-session capability storage from OPEN message negotiation (already partially wired in Phase 10 via `peer_is_4byte`)
- Negotiated hold time exposed via gRPC GetOperationalState response
- Route Refresh capability gating — only send ROUTE-REFRESH to peers that advertised capability code 2
- Configurable connect-retry interval per peer (RFC 4271 §8.2.2 ConnectRetryTimer)
- Always-compare-med option for MED comparison across different origin ASes (RFC 4271 §9.1.2.2 step d)

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| SESS-04 | Router tracks negotiated capabilities per session (route refresh, 4-byte ASN) | `PeerInfo` already has `peer_is_4byte`; add `peer_supports_route_refresh: bool`; both derived from `peer_open.capabilities` in `ReportSessionEstablished` action handler |
| SESS-05 | Router exposes negotiated hold time via gRPC GetOperationalState | `negotiated_hold_time` already in `PeerEvent::SessionEstablished`; store per-peer in `router.rs` `peer_states` map; add field to proto `BgpNeighborSummary` and `OperationalState` Rust struct |
| SESS-06 | User can configure per-peer connect-retry interval | Add `connect_retry_interval: u64` (serde default 30) to `PeerConfig`; replace hardcoded `Duration::from_secs(30)` in `session.rs:156` with value from `config.connect_retry_interval` |
| SESS-07 | Router compares MED across different ASes when always-compare-med is enabled | Add `always_compare_med: bool` (serde default false) to `RouterConfig`; thread to `compare_routes` call site; modify `step_med` to skip the same-AS guard when flag is true |
</phase_requirements>

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `serde` + `toml` | 1.x / 0.8 | Config field deserialization | Already used throughout; `#[serde(default)]` pattern is established |
| `tonic` / `prost` | 0.14 | gRPC proto extension | Already integrated; add field to `.proto`, regenerate |
| `tokio` | 1.x | Async timer / channel primitives | Already the runtime; `Duration` for connect-retry |

### No New Dependencies
This phase requires zero new crate dependencies. Every change is plumbing within existing patterns.

**Version verification:** All packages already in `Cargo.toml`. No new installs needed.

## Architecture Patterns

### Recommended Changes by File

```
src/
├── rib/types.rs          # Add peer_supports_route_refresh to PeerInfo
├── session.rs            # Read connect_retry_interval from config; thread peer_info fields
├── config/types.rs       # Add connect_retry_interval (PeerConfig), always_compare_med (RouterConfig)
├── decision/select.rs    # Modify step_med for always_compare_med
├── router.rs             # Store negotiated_hold_time per peer; build enriched GetOperationalState
├── management/commands.rs # Add hold_time to OperationalState neighbor tuple
├── management/server.rs  # Pass hold_time into BgpNeighborSummary proto
└── proto/openrouter.proto # Add negotiated_hold_time field to BgpNeighborSummary
```

### Pattern 1: Extending PeerInfo (SESS-04)

**What:** Add `peer_supports_route_refresh: bool` to `PeerInfo` in `rib/types.rs`. Populated at the same location as `peer_is_4byte` in `session.rs`.

**When to use:** Any time a per-session capability needs gating future behavior.

**Example:**
```rust
// src/rib/types.rs
pub struct PeerInfo {
    pub peer_addr: SocketAddr,
    pub bgp_id: Ipv4Addr,
    pub remote_as: u32,
    pub peer_is_4byte: bool,
    /// Whether the peer advertised Route Refresh capability (code 2) in its OPEN.
    pub peer_supports_route_refresh: bool,
}

// src/session.rs — inside ReportSessionEstablished action handler
let peer_is_4byte = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::FourOctetAsn(_)));
let peer_supports_route_refresh = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::RouteRefresh));
session_state.peer_info = Some(PeerInfo {
    peer_addr: SocketAddr::new((*peer_addr).into(), 179),
    bgp_id: peer_open.bgp_id,
    remote_as,
    peer_is_4byte,
    peer_supports_route_refresh,
});
```

### Pattern 2: Configurable Connect-Retry Interval (SESS-06)

**What:** Add `connect_retry_interval` to `PeerConfig` with `serde(default)`. Replace the hardcoded 30-second constant in `session.rs:156`.

**Key observation:** The `Action::StartConnectRetryTimer` in `session.rs` hardcodes `Duration::from_secs(30)`. The `PeerConfig` is available in `peer_session_task` as `config`. The fix is:

```rust
// src/config/types.rs
#[derive(Debug, Clone, Deserialize)]
pub struct PeerConfig {
    // ... existing fields ...
    #[serde(default = "default_connect_retry_interval")]
    pub connect_retry_interval: u64, // seconds, RFC 4271 §8.2.2
}

fn default_connect_retry_interval() -> u64 { 30 }

// src/session.rs — in execute_actions, Action::StartConnectRetryTimer arm:
Action::StartConnectRetryTimer => {
    // config is not in scope here — must pass interval through parameter
    *connect_retry_timer = Some(Box::pin(
        tokio::time::sleep(Duration::from_secs(connect_retry_interval))
    ));
}
```

**Important:** `execute_actions` does not currently receive `PeerConfig` directly — it receives `peer_addr: &Ipv4Addr`. The `connect_retry_interval` value must be threaded as an additional parameter to `execute_actions`, or pre-read from config before calling it. The cleanest approach: add `connect_retry_interval: Duration` as a parameter to `execute_actions` (alongside the existing `negotiated_hold_time: Duration` parameter).

### Pattern 3: Exposing Negotiated Hold Time via gRPC (SESS-05)

**What:** Store `negotiated_hold_time` per peer in `router.rs`, then include it in `GetOperationalState` response.

**Data flow:**
1. `PeerEvent::SessionEstablished` already carries `negotiated_hold_time: Duration`
2. `router.rs` already has `peer_states: HashMap<Ipv4Addr, String>` (session state string)
3. Extend to `HashMap<Ipv4Addr, PeerRuntimeState>` holding both session state string and hold time
4. `OperationalState.neighbors` is currently `Vec<(String, String, u64)>` — add hold time as 4th element: `Vec<(String, String, u64, u32)>` (addr, state, prefixes, hold_time_secs)
5. Add `negotiated_hold_time` field to `BgpNeighborSummary` in proto

**Proto change:**
```protobuf
message BgpNeighborSummary {
  string peer_address = 1;
  string state = 2;
  uint64 prefixes_received = 3;
  uint32 negotiated_hold_time = 4;  // seconds, 0 when session not Established
}
```

**Cascade:** `OperationalState` in `commands.rs`, `ops_state_to_proto_response` in `server.rs`, and `GetOperationalState` handler in `router.rs` all need corresponding updates.

### Pattern 4: Always-Compare-MED (SESS-07)

**What:** Add `always_compare_med: bool` to `RouterConfig`. Thread it into the decision process. Modify `step_med` to skip the same-AS guard when enabled.

**Current `step_med` guard:**
```rust
fn step_med(a: &Route, b: &Route) -> Ordering {
    match (a.neighboring_as(), b.neighboring_as()) {
        (Some(as_a), Some(as_b)) if as_a == as_b => { /* compare */ }
        _ => None,
    }
}
```

**With always-compare-med:**
```rust
fn step_med(a: &Route, b: &Route, always_compare_med: bool) -> Option<Ordering> {
    let should_compare = always_compare_med || matches!(
        (a.neighboring_as(), b.neighboring_as()),
        (Some(as_a), Some(as_b)) if as_a == as_b
    );
    if !should_compare { return None; }
    let ma = a.med().unwrap_or(0);
    let mb = b.med().unwrap_or(0);
    if ma != mb { Some(mb.cmp(&ma)) } else { None }
}
```

**Threading:** `compare_routes` in `decision/select.rs` is called from `select_best`, which is called from `loc_rib.rs` or `decision/mod.rs`. The flag must reach `compare_routes` — simplest approach is to add it as a parameter or capture it in a closure at the call site.

**Alternatively:** Pass `always_compare_med: bool` as a parameter all the way through `compare_routes` and `select_best`, keeping them pure functions.

**Config deserialization:**
```rust
// src/config/types.rs
pub struct RouterConfig {
    // ... existing fields ...
    #[serde(default)]
    pub always_compare_med: bool,
}
```

### Anti-Patterns to Avoid

- **Global/static config for always_compare_med:** Do not use a thread-local or global static. Thread the flag from `RouterConfig` through the call chain.
- **Storing PeerInfo in RibManager for capability gating:** The `peer_supports_route_refresh` field lives on `PeerInfo` which is already passed with every `RibCommand::UpdateReceived`. For Route Refresh send gating (Phase 12), the flag will be looked up from the per-peer state in PeerManager — not stored in RibManager. Phase 11 only needs to store the flag in `PeerInfo`; no RibManager changes needed.
- **Modifying the FSM for connect-retry interval:** The FSM emits `Action::StartConnectRetryTimer` but has no concept of a configured duration — it is purely a state machine concern. The duration is resolved in `execute_actions`, where `config` is available. Do not add duration to FSM actions.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Per-session state storage | Custom peer state registry | Extend `PeerInfo` struct | Already carried through every RibCommand; just add fields |
| Proto field addition | Manual encoding | `tonic-prost-build` codegen | Proto recompile is automatic on `cargo build` |
| Config defaults | Runtime init logic | `#[serde(default = "fn")]` | Established pattern, backward-compatible |

**Key insight:** Everything needed already exists. The task is wiring, not building.

## Common Pitfalls

### Pitfall 1: Breaking Existing Tests When Extending PeerInfo
**What goes wrong:** Adding `peer_supports_route_refresh: bool` to `PeerInfo` causes all test sites constructing `PeerInfo` to fail compilation (missing field).
**Why it happens:** Rust struct initialization requires all fields.
**How to avoid:** After adding the field, `cargo test` will show every construction site. Update all in the same commit. The test files that construct `PeerInfo` directly: `rib/types.rs` tests, `decision/select.rs` tests.
**Warning signs:** Compiler error "missing field `peer_supports_route_refresh`".

### Pitfall 2: Hardcoded peer_is_4byte=true in RibManager
**What goes wrong:** Phase 10 left a `// Phase 10: hardcode peer_is_4byte=true` comment in `rib/manager.rs:196-198`. Phase 11 must fix this: thread actual `PeerInfo` (which now carries the correct `peer_is_4byte`) to `apply_ebgp_outbound_attrs` instead of hardcoding `true`.
**Why it happens:** Phase 10 explicitly deferred this to Phase 11 (see STATE.md accumulated context).
**How to avoid:** The `populate_adj_rib_out` function needs the `peer_is_4byte` per peer. `PeerInfo` is already stored in routes (via `Route.peer_info`). At the point of calling `apply_ebgp_outbound_attrs`, `best_route.peer_info.peer_is_4byte` gives the correct value for the originating peer — but this is the *inbound* peer. The *outbound* peer's capability is what matters for encoding. This requires storing `PeerInfo` keyed by outbound peer address, or looking it up from `peer_senders`. The cleanest solution: add a `peer_capabilities: HashMap<SocketAddr, PeerInfo>` to `RibManager` populated by a new `RibCommand::PeerCapabilities` sent alongside `PeerUp`, OR extend `RibCommand::PeerUp` to carry `PeerInfo`.
**Warning signs:** 4-byte peers receiving 2-byte encoded UPDATEs after Phase 11.

### Pitfall 3: connect_retry_interval Not Reaching Session Task
**What goes wrong:** The outgoing retry loop in `peer_manager.rs` uses `tokio::time::sleep(Duration::from_secs(30))` for TCP reconnect delay (line 268), independent of the FSM connect-retry timer. There are two separate delays: the FSM's `Action::StartConnectRetryTimer` (in-session) and the post-session-end sleep in PeerManager's retry loop. SESS-06 likely means both should be configurable.
**Why it happens:** Dual retry paths — one inside the BGP FSM session, one in the outer reconnect loop.
**How to avoid:** Identify both hardcoded values. The `PeerConfig` is available in both locations (`config.connect_retry_interval` in `peer_session_task`, and `config.connect_retry_interval` in the closure in `spawn_peer`).
**Warning signs:** Session reconnects in 30s even when config specifies a different value.

### Pitfall 4: always_compare_med Threading Complexity
**What goes wrong:** `compare_routes` is a function called via `select_best` → `loc_rib`. Adding `always_compare_med` as a parameter cascades changes.
**Why it happens:** The decision process is stateless pure functions.
**How to avoid:** Pass `always_compare_med: bool` as a parameter to both `compare_routes` and `select_best`. Update all call sites. The test helpers in `decision/select.rs` call `compare_routes` directly and will need updating.
**Warning signs:** Tests calling `compare_routes(a, b)` fail to compile.

### Pitfall 5: Proto Regeneration Not Triggered
**What goes wrong:** After adding a field to `openrouter.proto`, `cargo build` regenerates the Rust bindings but `tonic::include_proto!` in `server.rs` may cache old output if `build.rs` doesn't detect the change.
**Why it happens:** Proto codegen is triggered by `build.rs` (via `tonic-prost-build`); it should auto-detect changes to `.proto` files.
**How to avoid:** Run `cargo clean` if proto changes are not reflected after build. This is a standard non-issue but worth knowing.

## Code Examples

Verified patterns from existing codebase:

### Adding serde default to config field (established pattern)
```rust
// src/config/types.rs — existing example from hold_time
#[serde(default = "default_hold_time")]
pub hold_time: u64,

fn default_hold_time() -> u64 { 90 }

// New fields follow same pattern:
#[serde(default = "default_connect_retry_interval")]
pub connect_retry_interval: u64,

fn default_connect_retry_interval() -> u64 { 30 }
```

### Capability detection from OPEN (existing pattern)
```rust
// src/session.rs:172 — existing, for peer_is_4byte
let peer_is_4byte = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::FourOctetAsn(_)));

// New, parallel pattern for route refresh:
let peer_supports_route_refresh = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::RouteRefresh));
```

### OperationalState neighbor entry (current shape)
```rust
// src/management/commands.rs — current type
pub neighbors: Vec<(String, String, u64)>,
//                   addr   state  prefixes

// After SESS-05 — add hold time:
pub neighbors: Vec<(String, String, u64, u32)>,
//                   addr   state  prefixes hold_time_secs
```

### MED step with always_compare_med
```rust
// src/decision/select.rs — proposed change
fn step_med(a: &Route, b: &Route, always_compare_med: bool) -> Option<Ordering> {
    let comparable = if always_compare_med {
        // RFC 4271 §9.1.2.2 step d option: compare regardless of neighboring AS
        a.med().is_some() || b.med().is_some()
    } else {
        // Default: only compare routes from same neighboring AS
        matches!(
            (a.neighboring_as(), b.neighboring_as()),
            (Some(as_a), Some(as_b)) if as_a == as_b
        )
    };
    if !comparable { return None; }
    let ma = a.med().unwrap_or(0);
    let mb = b.med().unwrap_or(0);
    if ma != mb { Some(mb.cmp(&ma)) } else { None }
}
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| `peer_is_4byte` hardcoded true | `peer_is_4byte` from OPEN | Phase 10 | Correct 4-byte encoding per peer |
| connect-retry hardcoded 30s | (still hardcoded) | Phase 11 task | Per-peer configurable retry |
| MED compared same-AS only | same-AS + always_compare_med option | Phase 11 task | Cross-AS MED comparison |
| hold time not exposed | negotiated hold time in GetOperationalState | Phase 11 task | Operational visibility |

**Note on Route Refresh gating:** `Capability::RouteRefresh` (code 2) is already parsed in `capabilities.rs:56`. The `Capability` enum is well-formed. The only missing piece is storing a derived `bool` in `PeerInfo`.

## Open Questions

1. **`peer_is_4byte` fix in RibManager (Phase 10 deferred item)**
   - What we know: STATE.md explicitly notes "Phase 11 threads PeerInfo to RibManager outbound path"
   - What's unclear: Whether SESS-04 scope includes fixing the hardcoded `true` or just adding `peer_supports_route_refresh`
   - Recommendation: Fix the hardcoded `true` as part of SESS-04 since it requires extending `RibCommand::PeerUp` to carry `PeerInfo` — which is the same infrastructure needed for capability gating

2. **always_compare_med: router-level vs peer-level**
   - What we know: RFC 4271 §9.1.2.2 describes it as a router-global option; FRR implements it as router-global
   - What's unclear: Not asked in CONTEXT.md
   - Recommendation: Implement as `RouterConfig.always_compare_med: bool` (router-global), matching RFC intent

3. **connect_retry_interval: FSM timer only or also PeerManager outer loop?**
   - What we know: RFC 4271 §8.2.2 ConnectRetryTimer is the FSM timer; PeerManager's outer reconnect loop is implementation-specific
   - Recommendation: Apply the configured value to both the FSM `StartConnectRetryTimer` action and the PeerManager outer reconnect sleep for consistent behavior

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[cfg(test)]` + `tokio::test` |
| Config file | none — standard `cargo test` |
| Quick run command | `cargo test` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| SESS-04 | `PeerInfo` carries `peer_supports_route_refresh` from OPEN capabilities | unit | `cargo test -p openrouter peer_supports_route_refresh` | ❌ Wave 0 |
| SESS-04 | `PeerInfo.peer_is_4byte` correctly threaded to outbound encoding (fix hardcoded true) | unit | `cargo test -p openrouter peer_is_4byte` | ❌ Wave 0 |
| SESS-05 | `GetOperationalState` response includes `negotiated_hold_time` for established session | unit | `cargo test -p openrouter negotiated_hold_time` | ❌ Wave 0 |
| SESS-06 | `connect_retry_interval` TOML field deserializes with default 30 | unit | `cargo test -p openrouter connect_retry_interval` | ❌ Wave 0 |
| SESS-06 | `StartConnectRetryTimer` action uses configured interval, not hardcoded 30 | unit | `cargo test -p openrouter connect_retry_configurable` | ❌ Wave 0 |
| SESS-07 | `always_compare_med = false` (default): MED skipped for different-AS routes | unit | `cargo test -p openrouter step4_med_skipped_different_as` | ✅ existing |
| SESS-07 | `always_compare_med = true`: lower MED wins even across different ASes | unit | `cargo test -p openrouter always_compare_med` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test`
- **Per wave merge:** `cargo test`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] Test for `PeerInfo.peer_supports_route_refresh` field presence and derivation — in `src/rib/types.rs` or `src/session.rs`
- [ ] Test for `connect_retry_interval` TOML deserialization — in `src/config/types.rs`
- [ ] Test for `always_compare_med` TOML deserialization — in `src/config/types.rs`
- [ ] Test for `always_compare_med = true` MED comparison across different ASes — in `src/decision/select.rs`
- [ ] Test for negotiated hold time in `GetOperationalState` — in `src/management/server.rs`

Note: `step4_med_skipped_different_as` in `decision/select.rs` already covers the default behavior (SESS-07 negative case).

## Sources

### Primary (HIGH confidence)
- Direct code inspection of `/home/anh/projects/openrouter/src/` — all findings from actual source files
- `src/bgp/capabilities.rs` — `Capability::RouteRefresh` already parsed (code 2)
- `src/rib/types.rs` — `PeerInfo` struct with existing `peer_is_4byte` field
- `src/session.rs:156` — hardcoded `Duration::from_secs(30)` for ConnectRetryTimer
- `src/decision/select.rs:43-53` — current `step_med` same-AS guard
- `src/rib/manager.rs:196-198` — explicit "Phase 10 hardcode" comment to fix in Phase 11
- `src/router.rs:73-75` — `peer_states: HashMap<Ipv4Addr, String>` for operational state
- `proto/openrouter.proto` — `BgpNeighborSummary` fields to extend
- `.planning/STATE.md` — "Phase 10: peer_is_4byte populated from session capabilities in PeerInfo, but outbound pipeline hardcodes true — Phase 11 threads PeerInfo to RibManager outbound path"

### Secondary (MEDIUM confidence)
- RFC 4271 §8.2.2 — ConnectRetryTimer specification
- RFC 4271 §9.1.2.2 — MED comparison, always-compare-med semantics
- RFC 2918 — Route Refresh capability code 2

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies; all changes in existing files
- Architecture: HIGH — code read directly; data flow traced end-to-end
- Pitfalls: HIGH — hardcoded Phase 10 deferrals explicitly documented in STATE.md and source comments

**Research date:** 2026-03-20
**Valid until:** 2026-04-20 (stable Rust codebase; no moving ecosystem targets)
