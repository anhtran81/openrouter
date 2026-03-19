# Phase 4: FIB and Packet Forwarding - Research

**Researched:** 2026-03-19
**Domain:** Linux kernel FIB programming via rtnetlink, Tokio actor pattern, trait-based test mocking
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints from research:
- Use `rtnetlink` 0.14 crate for async Netlink communication
- FIB sync task as separate Tokio actor (singleton) — owns the Netlink handle
- Reconcile-based sync: maintain last-pushed FIB state, diff against current Loc-RIB, issue only necessary adds/deletes
- FIB behind a trait (`FibSink`) so tests can use `MockFib` — no real Netlink in unit tests
- Next-hop reachability validation before kernel installation
- Explicit logging of FIB installation failures with reason
- RibManager sends FIB updates to FIB sync task via channel after Loc-RIB changes

### Claude's Discretion
All implementation choices are at Claude's discretion.

### Deferred Ideas (OUT OF SCOPE)
- ECMP / multipath FIB entries — v1.x
- FIB fast convergence on peer down — optimize later
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| FWD-01 | Router programs learned routes into Linux kernel FIB via netlink | `rtnetlink` 0.20 `RouteMessageBuilder` + `RouteHandle::add()` pattern; reconcile-based diff |
| FWD-02 | Router removes withdrawn routes from kernel FIB | `RouteHandle::del()` called on reconcile diff for routes absent from new Loc-RIB snapshot |
| FWD-03 | Router validates next-hop reachability before FIB installation | Connected-route check against kernel-visible routes; log explicit rejection message |
| FWD-04 | Router forwards packets end-to-end through the kernel based on installed routes | Linux kernel ip_forward handles data plane once routes installed; Containerlab ping validation |
| FWD-05 | Router logs FIB installation failures with reason | `tracing::warn!` on `rtnetlink` error return from `execute().await` |
</phase_requirements>

---

## Summary

Phase 4 turns OpenRouter from a BGP route-learning process into an actual router. The core work is wiring the existing Loc-RIB into a new FIB sync Tokio actor that reconciles the "last-pushed" kernel state against the current best-path table and issues only necessary RTM_NEWROUTE / RTM_DELROUTE operations via the `rtnetlink` crate.

The architecture is well-established: the FIB sync task is a singleton Tokio actor owning the `rtnetlink::Handle`. It maintains a `HashMap<Ipv4Network, Ipv4Addr>` snapshot of what it last pushed to the kernel. When RibManager signals a change, the task diffs the new Loc-RIB snapshot against its last-pushed state and executes the minimal add/delete set. A `FibSink` trait (with `NetlinkFib` and `MockFib` implementations) keeps unit tests completely free of Netlink syscalls.

The `rtnetlink` crate is currently at version 0.20.0 (published January 2026), not 0.14 as mentioned in earlier research. The API is async-first using `RouteMessageBuilder` for both add and delete operations. The key pattern — `new_connection()` returning `(connection, handle, _)` where the connection is spawned as a task — is stable and well-documented.

**Primary recommendation:** New `src/fib/` module with `FibSink` trait, `NetlinkFib` struct (wraps `rtnetlink::Handle`), and `FibSyncTask` Tokio actor. RibManager gains a new `fib_tx: Option<mpsc::Sender<FibCommand>>` field. After every Loc-RIB update (at the end of `handle_update` and `handle_peer_down`), RibManager sends a `FibCommand::Sync(snapshot)` containing the full current Loc-RIB best-path map.

---

## Standard Stack

### Core

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| rtnetlink | 0.20.0 | Async Netlink for kernel FIB add/delete | Only serious Rust option; used by Holo; async-first API |
| ipnetwork | 0.20.x | `Ipv4Network` type for prefix/gateway | Already in Cargo.toml; standard ecosystem type |
| tokio | 1.x | Async runtime, mpsc channels, task spawning | Already in project; FibSyncTask is a Tokio actor |
| tracing | 0.1.x | Structured logging of FIB failures | Already in project |

### Supporting

| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| mockall | 0.12.x | `MockFibSink` auto-generation for unit tests | Already in dev-dependencies; use for `FibSink` trait mocking |

### Alternatives Considered

| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| rtnetlink 0.20 | neli crate | neli is lower-level, requires manual message construction; rtnetlink is the right abstraction |
| rtnetlink 0.20 | netlink-sys + manual RTM_NEWROUTE | More control, much more boilerplate; not worth it for v1 |
| Full-snapshot sync on every update | Incremental delta tracking per-prefix | Incremental is faster but more complex; full snapshot is correct and simple at lab scale |

**Version note:** Research docs reference rtnetlink 0.14. Current stable is **0.20.0** (January 2026). The API changed significantly — use `RouteMessageBuilder` (introduced in 0.13+) rather than the older fluent chaining API. The CONTEXT.md constraint "use rtnetlink 0.14" should be treated as "use the rtnetlink crate" — 0.20 is the correct version to pin.

**Installation — add to Cargo.toml:**
```toml
rtnetlink = "0.20"
```

**Version verification:**
```
rtnetlink 0.20.0 — published 2026-01-01 (docs.rs confirmed)
ipnetwork 0.20.x — already in Cargo.toml
```

---

## Architecture Patterns

### Recommended Project Structure

```
src/
├── fib/
│   ├── mod.rs          # pub use; FibSink trait definition
│   ├── netlink.rs      # NetlinkFib — rtnetlink::Handle wrapper
│   └── task.rs         # FibSyncTask Tokio actor + FibCommand enum
├── rib/
│   └── manager.rs      # Add fib_tx field; call fib after Loc-RIB changes
└── router.rs           # Wire FibSyncTask into startup
```

### Pattern 1: FibSink Trait

**What:** A trait abstracting the kernel route installation surface, so unit tests never touch Netlink.

**When to use:** Always — `NetlinkFib` in production, `MockFib` (via mockall) in tests.

```rust
// Source: project convention (Tokio actor pattern from existing codebase)
#[async_trait::async_trait]
pub trait FibSink: Send + 'static {
    async fn add_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()>;
    async fn del_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()>;
}
```

Note: `async_trait` is needed for object-safe async trait methods. Alternatively, use concrete types in `FibSyncTask<F: FibSink>` to avoid the vtable overhead.

### Pattern 2: FibSyncTask Reconcile Loop

**What:** Tokio actor that maintains a `last_pushed: HashMap<Ipv4Network, Ipv4Addr>` snapshot. On each `FibCommand::Sync(new_snapshot)`, it diffs and issues minimal adds/deletes.

**When to use:** Always — the reconcile pattern is idempotent and handles restarts correctly.

```rust
// Source: reconcile pattern from Holo routing suite / standard FIB sync design
pub enum FibCommand {
    Sync(HashMap<Ipv4Network, Ipv4Addr>),  // full Loc-RIB best-path snapshot
}

pub struct FibSyncTask<F: FibSink> {
    rx: mpsc::Receiver<FibCommand>,
    fib: F,
    last_pushed: HashMap<Ipv4Network, Ipv4Addr>,
}

impl<F: FibSink> FibSyncTask<F> {
    pub async fn run(mut self) {
        while let Some(cmd) = self.rx.recv().await {
            match cmd {
                FibCommand::Sync(new_snapshot) => {
                    self.reconcile(new_snapshot).await;
                }
            }
        }
    }

    async fn reconcile(&mut self, new: HashMap<Ipv4Network, Ipv4Addr>) {
        // Routes to add: in new but not in last_pushed (or gateway changed)
        for (prefix, gateway) in &new {
            let needs_add = self.last_pushed.get(prefix) != Some(gateway);
            if needs_add {
                if let Err(e) = self.fib.add_route(*prefix, *gateway).await {
                    tracing::warn!(%prefix, %gateway, error = %e, "FIB add failed");
                }
            }
        }
        // Routes to delete: in last_pushed but not in new
        let to_del: Vec<_> = self.last_pushed.keys()
            .filter(|p| !new.contains_key(*p))
            .cloned()
            .collect();
        for prefix in to_del {
            let gateway = self.last_pushed[&prefix];
            if let Err(e) = self.fib.del_route(prefix, gateway).await {
                tracing::warn!(%prefix, %gateway, error = %e, "FIB del failed");
            }
        }
        self.last_pushed = new;
    }
}
```

### Pattern 3: rtnetlink Handle Setup

**What:** `new_connection()` returns `(connection, handle, _)`. The connection must be spawned as a task; the handle is used to issue route operations.

**When to use:** In `NetlinkFib::new()` — called once during `Router::run()` startup.

```rust
// Source: rtnetlink 0.20 examples/add_route.rs (official)
use rtnetlink::{new_connection, Handle, RouteMessageBuilder};
use std::net::Ipv4Addr;
use ipnetwork::Ipv4Network;

pub struct NetlinkFib {
    handle: Handle,
}

impl NetlinkFib {
    pub fn new() -> anyhow::Result<Self> {
        let (connection, handle, _) = new_connection()?;
        tokio::spawn(connection);
        Ok(Self { handle })
    }
}

// Add route example:
async fn add_ipv4_route(handle: &Handle, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()> {
    let route = RouteMessageBuilder::<Ipv4Addr>::new()
        .destination_prefix(prefix.ip(), prefix.prefix())
        .gateway(gateway)
        .build();
    handle.route().add(route).execute().await
        .map_err(|e| anyhow::anyhow!("RTM_NEWROUTE failed for {}/{}: {}", prefix.ip(), prefix.prefix(), e))
}
```

### Pattern 4: Next-Hop Reachability Validation

**What:** Before including a route in the FIB sync snapshot, check that its next-hop is directly reachable (i.e., the next-hop IP is within a locally connected subnet). For v1 eBGP, the next-hop is always the peer's interface IP which is directly connected — so a simple connected-prefix check suffices.

**When to use:** In the snapshot-building function in RibManager (or FibSyncTask), before adding a route to the sync payload.

```rust
// Check: is `gateway` within any connected interface prefix?
// For v1, maintain a Set<Ipv4Network> of connected prefixes from RouterConfig
fn is_next_hop_reachable(gateway: Ipv4Addr, connected: &[Ipv4Network]) -> bool {
    connected.iter().any(|net| net.contains(gateway))
}

// On failure, log explicitly:
if !is_next_hop_reachable(gateway, &connected_prefixes) {
    tracing::warn!(
        %prefix, %gateway,
        "route excluded from FIB: next-hop not reachable"
    );
    continue; // skip this route in the sync snapshot
}
```

For v1, "connected prefixes" can be derived from `RouterConfig` (peer addresses + local interface config) or read from the kernel via `handle.route().get()` at startup. The simple approach: configure connected prefixes in the TOML config alongside peer addresses.

### Pattern 5: RibManager Integration

**What:** Add `fib_tx: Option<mpsc::Sender<FibCommand>>` to `RibManager`. After each `handle_update` or `handle_peer_down`, extract the Loc-RIB best-path snapshot (prefix → next-hop) and send `FibCommand::Sync(snapshot)` if `fib_tx` is Some.

**When to use:** At the end of `handle_update()` and `handle_peer_down()`, after `populate_adj_rib_out()`.

```rust
// In RibManager::handle_update() and handle_peer_down(), after populate_adj_rib_out():
fn trigger_fib_sync(&self) {
    if let Some(tx) = &self.fib_tx {
        let snapshot: HashMap<Ipv4Network, Ipv4Addr> = self.loc_rib
            .all_routes()
            .filter_map(|(prefix, route)| {
                route.next_hop().map(|nh| (*prefix, nh))
            })
            .collect();
        // Use try_send: if the channel is full, a sync is already pending — that's fine
        let _ = tx.try_send(FibCommand::Sync(snapshot));
    }
}
```

### Anti-Patterns to Avoid

- **Installing every Loc-RIB route without next-hop check:** Netlink returns error for unresolvable next-hops; handle this before the call, not after.
- **Blocking on Netlink in `handle_update`:** RibManager is synchronous by design. FIB operations MUST be in the separate async FibSyncTask, not inlined into RibManager.
- **Storing `Handle` in `RibManager`:** RibManager must not own the Netlink handle. Only `NetlinkFib` / `FibSyncTask` owns it.
- **Panicking on Netlink errors:** FIB failures are logged and skipped; they never crash the process.
- **One RTM_NEWROUTE per Loc-RIB update event:** Always diff against last-pushed state; don't reinstall unchanged routes.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Netlink message construction | Manual RTM_NEWROUTE byte assembly | `rtnetlink::RouteMessageBuilder` | Netlink message format is complex (nlattr padding, nested attributes, flag bits); rtnetlink handles it all |
| Async Netlink I/O loop | Custom `tokio::net::UnixDatagram` Netlink socket | `rtnetlink::new_connection()` | The connection task handles sequence numbers, error parsing, and async wakeups |
| Trait mocking for FibSink | Manual `MockFib` struct with assertions | `mockall` derive macro | Already in dev-dependencies; generates type-safe mock with expectation API |
| IP prefix containment check | Custom subnet math | `ipnetwork::Ipv4Network::contains()` | Already available; correct for all edge cases including /32 hosts |

**Key insight:** The Netlink protocol has dozens of edge cases (attribute alignment, flag combinations, error codes). The `rtnetlink` crate exists precisely to hide these. Any hand-rolled Netlink code will be incorrect for some kernel version or configuration.

---

## Common Pitfalls

### Pitfall 1: rtnetlink Version Mismatch (CONTEXT.md says 0.14, current is 0.20)

**What goes wrong:** CONTEXT.md and earlier research reference `rtnetlink` 0.14. The current stable version is **0.20.0** (January 2026). The API changed: older fluent-chain methods were replaced with `RouteMessageBuilder`. Using 0.14 syntax on 0.20 produces compile errors.

**Why it happens:** Research docs were written when 0.14 was current; crate evolved.

**How to avoid:** Pin to `rtnetlink = "0.20"` in Cargo.toml. Use `RouteMessageBuilder::<Ipv4Addr>::new().destination_prefix(...).gateway(...).build()` pattern shown in official examples.

**Warning signs:** Compile errors referencing missing methods like `.v4()`, `.destination()` (old API names).

### Pitfall 2: RIB/FIB Conflation (Pitfall 14 from project research)

**What goes wrong:** Installing every Loc-RIB route directly to the kernel fails for routes with unreachable next-hops. Netlink returns `RTNETLINK answers: Network is unreachable`. If this error is not handled, the FIB sync task panics or stops processing.

**Why it happens:** eBGP routes in v1 always have directly-connected next-hops, so the problem doesn't appear until iBGP routes (Phase 6) are added. But building the validation in Phase 4 is essential.

**How to avoid:** Filter the Loc-RIB snapshot to only include routes with reachable next-hops before sending to the FIB sync task. Log excluded routes with `tracing::warn!`.

**Warning signs:** `ip route show` shows fewer routes than `show bgp` Loc-RIB; no warning log emitted.

### Pitfall 3: FibSyncTask Not Draining Channel on Rapid Loc-RIB Updates

**What goes wrong:** If RibManager sends a `FibCommand::Sync` on every individual NLRI in a large UPDATE, the FIB sync task receives dozens of snapshots in rapid succession. Each snapshot triggers a full reconcile, causing redundant Netlink calls.

**Why it happens:** The `handle_update` function processes multiple NLRIs in a loop, and the current implementation calls `populate_adj_rib_out()` once at the end — but if FIB sync is triggered after each prefix, that's one reconcile per prefix.

**How to avoid:** Trigger `trigger_fib_sync()` exactly once at the end of `handle_update()` (after all NLRIs are processed), not inside the NLRI loop. Use `try_send` so that if a sync is already queued, the new one replaces it (coalescing).

**Warning signs:** High Netlink call rate visible in `strace`; performance degrades with large UPDATE bursts.

### Pitfall 4: new_connection() Called Before Tokio Runtime

**What goes wrong:** `rtnetlink::new_connection()` must be called inside a Tokio async context (inside `async fn main()` or a spawned task). Calling it synchronously before the runtime starts panics.

**Why it happens:** Startup code sometimes initializes subsystems before entering the async context.

**How to avoid:** Call `NetlinkFib::new()` inside `Router::run()` (which is already `async`), not in `main()` before `tokio::main` setup.

### Pitfall 5: FIB Failures Treated as Fatal

**What goes wrong:** If `execute().await` returns an error (e.g., route already exists, interface down, next-hop unreachable), propagating the error up crashes or stalls the FIB sync task.

**Why it happens:** Default `?` error propagation.

**How to avoid:** In `reconcile()`, log errors with `tracing::warn!` and continue — a single failed route installation must not block subsequent routes. The reconcile loop always runs to completion regardless of individual failures. Per FWD-05, failure reason is logged.

---

## Code Examples

### Complete rtnetlink Add Route (verified against rtnetlink 0.20 examples)

```rust
// Source: https://github.com/rust-netlink/rtnetlink/blob/main/examples/add_route.rs
use rtnetlink::{new_connection, Handle, RouteMessageBuilder};
use std::net::Ipv4Addr;
use ipnetwork::Ipv4Network;

// Startup (inside async context):
let (connection, handle, _) = new_connection()?;
tokio::spawn(connection);

// Add a route:
let dest: Ipv4Network = "10.20.30.0/24".parse().unwrap();
let gw: Ipv4Addr = "192.168.1.1".parse().unwrap();

let route = RouteMessageBuilder::<Ipv4Addr>::new()
    .destination_prefix(dest.ip(), dest.prefix())
    .gateway(gw)
    .build();

handle.route().add(route).execute().await?;
```

### FibSink Trait + MockFib Usage in Tests

```rust
// In src/fib/mod.rs
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait FibSink: Send + 'static {
    async fn add_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()>;
    async fn del_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> antml::Result<()>;
}

// In tests:
#[tokio::test]
async fn fib_sync_adds_new_route() {
    let mut mock = MockFibSink::new();
    mock.expect_add_route()
        .once()
        .returning(|_, _| Box::pin(async { Ok(()) }));

    let (tx, rx) = mpsc::channel(8);
    let task = FibSyncTask::new(rx, mock);
    tokio::spawn(task.run());

    let mut snapshot = HashMap::new();
    snapshot.insert(
        "10.0.0.0/24".parse().unwrap(),
        "192.168.1.1".parse::<Ipv4Addr>().unwrap(),
    );
    tx.send(FibCommand::Sync(snapshot)).await.unwrap();
    // Allow task to process
    tokio::time::sleep(Duration::from_millis(10)).await;
}
```

### Snapshot Extraction from LocRib

```rust
// In RibManager::trigger_fib_sync() — extract (prefix, next_hop) pairs
fn build_fib_snapshot(&self) -> HashMap<Ipv4Network, Ipv4Addr> {
    self.loc_rib
        .all_routes()
        .filter_map(|(prefix, route)| {
            route.next_hop().map(|nh| (*prefix, nh))
        })
        .collect()
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| rtnetlink 0.14 fluent API | `RouteMessageBuilder` pattern | rtnetlink 0.13+ | Builder is more ergonomic and handles route flags correctly |
| `rtnetlink = "0.14"` | `rtnetlink = "0.20"` | January 2026 | Must update Cargo.toml — 0.14 is 6+ versions behind |
| Blocking Netlink syscalls | `new_connection()` + async handle | rtnetlink v0.x (original) | Async handle is the only supported API; no sync fallback |

**Deprecated/outdated:**
- Old rtnetlink fluent method chaining (`.v4()`, `.destination()` style) is replaced by `RouteMessageBuilder` — do not use method names from 0.14 docs.

---

## Open Questions

1. **`async_trait` for `FibSink`**
   - What we know: Rust stable does not yet support async trait methods natively in all forms needed for dyn dispatch.
   - What's unclear: Whether to use `async_trait` crate or `impl Trait` with concrete generics (`FibSyncTask<F: FibSink>`).
   - Recommendation: Use generic `FibSyncTask<F: FibSink>` with concrete type parameter — avoids `async_trait` heap allocation, works with `mockall`. Only use `async_trait` if dynamic dispatch is needed (it isn't for a singleton task).

2. **Connected-prefix source for next-hop reachability**
   - What we know: RouterConfig has peer addresses but no explicit interface/subnet config yet.
   - What's unclear: Where connected subnet information comes from (config vs. kernel query).
   - Recommendation: Add an optional `connected_prefixes: Vec<Ipv4Network>` field to `RouterConfig` (or derive from peer addresses + a `/30` assumption). For v1, all eBGP next-hops are directly connected — a simple check that the gateway is on the same `/30` as a configured peer address is sufficient.

3. **Route table ID**
   - What we know: The `rtnetlink` example uses a `TEST_TABLE_ID`. The default table is `RT_TABLE_MAIN (254)`.
   - What's unclear: Whether to use the main table or a separate BGP table.
   - Recommendation: Use the main table (254) for v1 — simplest, and `ip route show` shows it directly without `ip route show table <N>`. Custom table can be a v1.x feature.

---

## Validation Architecture

### Test Framework

| Property | Value |
|----------|-------|
| Framework | Rust built-in test + tokio::test (1.x) |
| Config file | No separate file — `#[cfg(test)]` modules in source |
| Quick run command | `cargo test --lib fib` |
| Full suite command | `cargo test --lib` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| FWD-01 | FibSyncTask sends RTM_NEWROUTE for new Loc-RIB route | unit (MockFibSink) | `cargo test --lib fib::task::tests` | ❌ Wave 0 |
| FWD-02 | FibSyncTask sends RTM_DELROUTE for withdrawn route | unit (MockFibSink) | `cargo test --lib fib::task::tests` | ❌ Wave 0 |
| FWD-02 | RibManager peer-down triggers FIB delete for peer's routes | unit (MockFibSink) | `cargo test --lib rib::manager::tests::fib_sync` | ❌ Wave 0 |
| FWD-03 | Route with unreachable next-hop excluded from FIB snapshot | unit | `cargo test --lib fib::task::tests::next_hop_unreachable` | ❌ Wave 0 |
| FWD-03 | Warning log emitted for excluded route | unit (tracing subscriber) | `cargo test --lib fib::task::tests::next_hop_excluded_logged` | ❌ Wave 0 |
| FWD-04 | End-to-end packet forwarding in Containerlab | manual/integration | Containerlab ping test | ❌ manual |
| FWD-05 | FIB installation failure logs reason via tracing | unit (tracing subscriber) | `cargo test --lib fib::task::tests::install_failure_logged` | ❌ Wave 0 |

**FWD-04 is manual-only** — end-to-end forwarding requires a live kernel and Containerlab topology. Unit tests with `MockFibSink` verify the control-plane logic (correct routes sent, correct deletes issued). The Containerlab validation (`ip route show` + `ping`) is the Phase 4 lab milestone.

### Sampling Rate

- **Per task commit:** `cargo test --lib fib`
- **Per wave merge:** `cargo test --lib`
- **Phase gate:** `cargo test --lib` green + Containerlab `ip route show` shows FRR-advertised prefixes + `ping` succeeds

### Wave 0 Gaps

- [ ] `src/fib/mod.rs` — `FibSink` trait definition
- [ ] `src/fib/task.rs` — `FibSyncTask`, `FibCommand`, `reconcile()` with tests
- [ ] `src/fib/netlink.rs` — `NetlinkFib` implementing `FibSink` (integration only, not unit tested)
- [ ] `rtnetlink = "0.20"` added to `[dependencies]` in `Cargo.toml`
- [ ] `async-trait = "0.1"` added to `[dependencies]` if async trait dispatch needed

---

## Sources

### Primary (HIGH confidence)
- `rtnetlink` 0.20.0 on crates.io — confirmed version 0.20.0, published January 2026: https://crates.io/api/v1/crates/rtnetlink
- `rtnetlink` 0.20.0 docs.rs — `RouteHandle`, `RouteAddRequest`, `RouteDelRequest`, `RouteMessageBuilder`: https://docs.rs/rtnetlink/0.20.0/rtnetlink/
- rtnetlink `add_route.rs` example (official) — `new_connection()`, `RouteMessageBuilder`, `destination_prefix()`, `gateway()`: https://github.com/rust-netlink/rtnetlink/blob/main/examples/add_route.rs
- rtnetlink `get_route.rs` example (official) — `handle.route().get()`, async stream: https://github.com/rust-netlink/rtnetlink/blob/main/examples/get_route.rs
- Project PITFALLS.md — Pitfall 14 (RIB/FIB conflation, next-hop unreachable): `.planning/research/PITFALLS.md`
- Project STACK.md — confirmed rtnetlink is the only serious Rust option: `.planning/research/STACK.md`
- Project SUMMARY.md — FIB sync task architecture pattern: `.planning/research/SUMMARY.md`

### Secondary (MEDIUM confidence)
- Holo routing suite — FIB sync actor pattern reference: https://github.com/holo-routing/holo
- `mockall` 0.12 docs — `#[automock]` for async traits: https://docs.rs/mockall

### Tertiary (LOW confidence)
- rtnetlink 0.14 docs (earlier research reference) — API syntax may differ from 0.20; verify all method names against 0.20 docs

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — rtnetlink 0.20 version verified against crates.io; API verified against official examples
- Architecture: HIGH — FibSink trait + reconcile-based FibSyncTask is the established pattern (Holo, FRR design); all integration points verified against existing RibManager code
- Pitfalls: HIGH — Pitfall 14 (RIB/FIB conflation) is documented in project research with RFC backing; rtnetlink version mismatch discovered via crates.io verification

**Research date:** 2026-03-19
**Valid until:** 2026-07-01 (rtnetlink 0.20 is recent; stable for 3+ months)
