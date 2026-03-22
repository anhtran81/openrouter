# Phase 21: FIB IPv6 Sync - Research

**Researched:** 2026-03-22
**Domain:** Linux netlink IPv6 route installation / rtnetlink 0.20 Rust API
**Confidence:** HIGH

## Summary

Phase 21 extends the existing IPv4 FIB sync layer with a parallel IPv6 counterpart. The project already has a fully working pattern: `FibSink` trait + `NetlinkFib` + `FibSyncTask` + channel wiring in `RibManager`. This phase mirrors that pattern exactly for IPv6, with one additional concern: link-local next-hops (fe80::) require `RTA_OIF` (output interface index) to be set, because the kernel cannot route link-local addresses without knowing which interface to use.

The rtnetlink 0.20 `RouteMessageBuilder::<Ipv6Addr>` is already present and used for IPv4 — the IPv6 variant has the same builder API including `.gateway(Ipv6Addr)`, `.destination_prefix(Ipv6Addr, u8)`, `.protocol()`, and `.output_interface(u32)` (from the generic `impl<T>` block). The OIF method (`output_interface`) is confirmed in the builder source to push `RouteAttribute::Oif(index)`, which becomes `RTA_OIF` in the netlink message.

Interface index resolution for link-local next-hops is the main design decision. The simplest viable approach — consistent with how IPv4 uses `connected_prefixes` for reachability checks — is to add an optional `interface_index: Option<u32>` config field per peer (or globally for V6 FIB) and pass it through the snapshot. The snapshot type for V6 becomes `HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>` where the `Option<u32>` is the OIF for link-local next-hops and `None` for global next-hops.

**Primary recommendation:** Create `FibSinkV6` trait, `NetlinkFibV6` implementation, and `FibSyncTaskV6` actor following the exact IPv4 pattern; add `fib_tx_v6: Option<mpsc::Sender<FibCommandV6>>` to `RibManager`; call `trigger_fib_sync_v6()` alongside `trigger_fib_sync()` in existing sync points.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion.

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- Whether to create separate `FibSinkV6` trait or extend `FibSink` (recommendation: separate parallel trait per project convention)
- How to resolve link-local next-hops to interface index for `RTA_OIF` (need interface lookup or config)
- Whether `FibSyncTaskV6` is a separate actor or combined with IPv4 FibSyncTask
- How LocRibV6 changes trigger FIB sync (channel from RibManager to FibSyncTaskV6)
- How to handle the `interface_index` needed for link-local routes (config or runtime lookup)

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| FIB-01 | Router installs IPv6 routes into kernel FIB via netlink | `RouteMessageBuilder::<Ipv6Addr>` with `.destination_prefix()` + `.gateway()` + `.protocol(Bgp)` — confirmed available in rtnetlink 0.20 |
| FIB-02 | Router withdraws IPv6 routes from kernel FIB via netlink | Same builder used with `handle.route().del()` — same pattern as IPv4 `del_route` |
| FIB-03 | Router sets RTA_OIF (interface index) for link-local IPv6 next-hops | `RouteMessageBuilder::output_interface(u32)` pushes `RouteAttribute::Oif(u32)` — confirmed in builder source |
</phase_requirements>

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| rtnetlink | 0.20 | Linux netlink route management | Already in Cargo.toml; used by existing `NetlinkFib` |
| netlink-packet-route | 0.28 | Route message types (`RouteProtocol`, `RouteAttribute`) | Already in Cargo.toml; required by rtnetlink |
| ipnetwork | 0.20 | `Ipv6Network` type for prefix representation | Already in Cargo.toml; used throughout RIB |
| async-trait | (existing) | `#[async_trait]` for `FibSinkV6` | Already used by `FibSink` |
| mockall | (existing) | `MockFibSinkV6` for unit tests | Already used by `MockFibSink` |
| tokio | (existing) | `mpsc` channel, `spawn` | Already used everywhere |

No new dependencies needed.

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| tracing | (existing) | `warn!` logging for FIB operation failures | Same pattern as IPv4 reconcile loop |
| anyhow | (existing) | Error wrapping for netlink failures | Same pattern as IPv4 |

## Architecture Patterns

### Recommended Project Structure
```
src/fib/
├── mod.rs           # FibSink trait + pub use exports — add FibSinkV6 here
├── netlink.rs       # NetlinkFib (IPv4) — add NetlinkFibV6 here or new file
├── task.rs          # FibSyncTask (IPv4) — add FibSyncTaskV6 / FibCommandV6 here
└── (no new files)   # Keep parallel to IPv4 within existing files
```

The IPv4 pattern uses 3 files. Add V6 types inline in the same files — this is consistent with how RIB V6 types were added inline (e.g., `loc_rib_v6.rs` is a new file, but `FibSinkV6` is lightweight enough to live in `mod.rs`).

### Pattern 1: Parallel Trait (FibSinkV6)

**What:** A separate `FibSinkV6` trait that mirrors `FibSink` with Ipv6 types and an `oif: Option<u32>` parameter for link-local support.

**When to use:** Always — per project convention "additive parallel V6 structs, not generics."

**Example:**
```rust
// src/fib/mod.rs
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait FibSinkV6: Send + 'static {
    async fn add_route_v6(
        &mut self,
        prefix: ipnetwork::Ipv6Network,
        gateway: std::net::Ipv6Addr,
        oif: Option<u32>,
    ) -> anyhow::Result<()>;

    async fn del_route_v6(
        &mut self,
        prefix: ipnetwork::Ipv6Network,
        gateway: std::net::Ipv6Addr,
    ) -> anyhow::Result<()>;
}
```

**Why `oif: Option<u32>` on `add_route_v6` but not `del_route_v6`:** Deletion only needs the prefix to match the kernel route — the gateway and OIF are not required by RTM_DELROUTE for IPv6 (kernel matches on destination prefix). This matches how IPv4 del_route works.

### Pattern 2: NetlinkFibV6 Implementation

**What:** Wraps the same `Handle` to issue RTM_NEWROUTE/RTM_DELROUTE for IPv6.

**When to use:** Production path in `Router::run()`.

**Example:**
```rust
// Source: rtnetlink 0.20 builder.rs (verified in source)
impl FibSinkV6 for NetlinkFibV6 {
    async fn add_route_v6(
        &mut self,
        prefix: Ipv6Network,
        gateway: Ipv6Addr,
        oif: Option<u32>,
    ) -> anyhow::Result<()> {
        let mut builder = RouteMessageBuilder::<Ipv6Addr>::new()
            .destination_prefix(prefix.ip(), prefix.prefix())
            .gateway(gateway)
            .protocol(RouteProtocol::Bgp);
        if let Some(idx) = oif {
            builder = builder.output_interface(idx);
        }
        let route = builder.build();
        self.handle.route().add(route).execute().await
            .map_err(|e| anyhow::anyhow!("RTM_NEWROUTE v6 failed: {}", e))
    }
}
```

**Critical:** `output_interface(u32)` is on the generic `impl<T> RouteMessageBuilder<T>` block — it is available for both Ipv4Addr and Ipv6Addr instantiations. Source: `/home/anh/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rtnetlink-0.20.0/src/route/builder.rs` line 61-64.

### Pattern 3: FibCommandV6 and FibSyncTaskV6

**What:** Parallel enum and actor for IPv6 FIB snapshots.

**Snapshot type decision:** `HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>` where the tuple carries gateway + optional OIF. This is needed because link-local detection (`gateway.is_unicast_link_local()` or `is_link_local()`) determines whether OIF is required.

**Example:**
```rust
// src/fib/task.rs
pub enum FibCommandV6 {
    Sync(HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>),
}

pub struct FibSyncTaskV6<F: FibSinkV6> {
    rx: mpsc::Receiver<FibCommandV6>,
    fib: F,
    last_pushed: HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>,
}
```

**Reconcile logic:** Same diff algorithm as IPv4 — iterate new snapshot, add if prefix missing or (gateway, oif) changed; then remove entries in `last_pushed` not in new.

### Pattern 4: RibManager V6 FIB Wiring

**What:** Add `fib_tx_v6: Option<mpsc::Sender<FibCommandV6>>` to `RibManager`, a `with_fib_v6()` builder method, `build_fib_snapshot_v6()`, and `trigger_fib_sync_v6()`.

**Call sites for `trigger_fib_sync_v6()`:** Exactly the same places that call `trigger_fib_sync()` — which are lines 660, 756, and 905 in `src/rib/manager.rs`. The planner should add `self.trigger_fib_sync_v6()` immediately after each existing `self.trigger_fib_sync()` call.

**`build_fib_snapshot_v6()` logic:**
```rust
fn build_fib_snapshot_v6(&self) -> HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)> {
    self.loc_rib_v6
        .all_routes()
        .filter_map(|(prefix, route)| {
            let nh = route.next_hop_v6()?;
            // Link-local next-hops need OIF; look up from MpReachNlri link-local
            // or from config — see "Link-local OIF resolution" section below
            let oif = resolve_oif_for_nexthop(&route, &self.config);
            Some((*prefix, (nh, oif)))
        })
        .collect()
}
```

### Pattern 5: Router V6 FIB Actor Wiring

```rust
// src/router.rs — inside Router::run(), after existing IPv4 FIB setup
let netlink_fib_v6 = crate::fib::netlink::NetlinkFibV6::new()
    .expect("Failed to open IPv6 Netlink connection");
let (fib_tx_v6, fib_rx_v6) = mpsc::channel::<crate::fib::FibCommandV6>(8);
let fib_task_v6 = crate::fib::FibSyncTaskV6::new(fib_rx_v6, netlink_fib_v6);
tokio::spawn(fib_task_v6.run());

let rib_manager = RibManager::new(rib_rx, self.config.clone())
    .with_fib(fib_tx)
    .with_fib_v6(fib_tx_v6);  // NEW
```

### Link-local OIF Resolution

This is the key design question flagged in STATE.md as a blocker. Two viable approaches:

**Option A: Config-driven `interface_index` per peer (Recommended)**

Add `interface_index: Option<u32>` to `PeerConfig`. The `build_fib_snapshot_v6()` iterates routes, extracts `next_hop_link_local` from `MpReachNlri` (it is stored in the route's attributes), looks up the originating peer from `route.peer_info.peer_addr`, finds the peer's config, and returns `peer_config.interface_index`.

Pros: Simple, no runtime syscalls, testable with mock config. Consistent with how `local_address` is used for IPv4 outbound next-hop.

**Option B: Runtime netlink interface lookup**

On first encounter of a link-local next-hop, query netlink `RTM_GETADDR` to find which interface has that link-local address in its address list.

Pros: Zero config. Cons: Requires async netlink query in snapshot path (complex), caching required, adds latency.

**Decision (Claude's discretion):** Use Option A. Add `interface_index: Option<u32>` to `PeerConfig` with `#[serde(default)]`. Routes with link-local next-hop and no configured interface_index are excluded from FIB with a `tracing::warn!` (same pattern as IPv4 unreachable next-hop exclusion).

**Detecting link-local next-hops:** `Ipv6Addr::is_unicast_link_local()` is not stable Rust yet. Use the prefix check: `(gateway.segments()[0] & 0xffc0) == 0xfe80`.

### Anti-Patterns to Avoid

- **Generic `FibSink<A: IpAddr>`:** Project convention is additive parallel structs, not generics. The IPv4 test suite (300+ tests) must remain untouched.
- **Combining IPv4 and IPv6 FibSyncTask into one actor:** Shared state between address families adds complexity and risks breaking IPv4 paths.
- **Ignoring OIF for link-local routes:** Kernel returns `EINVAL` or `ENETUNREACH` if you install an fe80:: gateway without `RTA_OIF`. The kernel has no way to resolve the next-hop without knowing the interface.
- **Reusing the same Netlink `Handle`:** Two separate `new_connection()` calls for IPv4 and IPv6 FIB is fine and avoids multiplexing concerns. Alternatively, reuse the same `Handle` — both work since rtnetlink routes are tagged by address family in the message header.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Route diff/reconcile | Custom diff logic | Mirror `FibSyncTask::reconcile()` exactly | Pattern already proven with 7 unit tests |
| Netlink message encoding | Manual byte packing | `RouteMessageBuilder::<Ipv6Addr>` | Handles address family header, attribute encoding |
| OIF attribute | Raw `rtattr` bytes | `.output_interface(u32)` on builder | Pushes `RouteAttribute::Oif(u32)` correctly |
| Link-local detection | Custom bit math | Compare prefix `0xfe80::/10` | Simple and stable without unstable Rust features |

## Common Pitfalls

### Pitfall 1: Missing RTA_OIF for fe80:: Next-Hops
**What goes wrong:** `RTM_NEWROUTE` succeeds without error but route is immediately rejected by kernel, or `ip -6 route show` shows the route but it is not actually resolvable. On stricter kernels, `EINVAL` is returned.
**Why it happens:** IPv6 link-local addresses are scoped to an interface. The kernel cannot route a packet to fe80::1 without knowing which interface to send it on.
**How to avoid:** Always check `is_link_local_gateway()` and set `RTA_OIF` before calling `add`. Exclude the route with a warning log if OIF is unknown rather than installing a broken route.
**Warning signs:** `ip -6 route show` shows `fe80::X dev <unknown>` or `RTM_NEWROUTE` returns `ENODEV` / `EINVAL`.

### Pitfall 2: Snapshot Type Mismatch Between FibCommandV6 and FibSinkV6
**What goes wrong:** `build_fib_snapshot_v6()` returns `HashMap<Ipv6Network, Ipv6Addr>` (dropping OIF) but `FibSinkV6::add_route_v6` expects `Option<u32>` — compile error or silent OIF loss.
**Why it happens:** Copying the IPv4 snapshot type `HashMap<Ipv4Network, Ipv4Addr>` without adding the OIF dimension.
**How to avoid:** From the start, define the V6 snapshot as `HashMap<Ipv6Network, (Ipv6Addr, Option<u32>)>`.

### Pitfall 3: `is_unicast_link_local()` Not Stable
**What goes wrong:** `Ipv6Addr::is_unicast_link_local()` requires `#![feature(ip)]` (nightly Rust).
**Why it happens:** The method exists in std but is behind a feature gate as of stable Rust.
**How to avoid:** Use `(addr.segments()[0] & 0xffc0) == 0xfe80` for stable detection. This matches the fe80::/10 prefix per RFC 4291.

### Pitfall 4: V6 FIB Sync Not Triggered on PeerDown
**What goes wrong:** IPv4 FIB is correctly cleaned up when a peer goes down, but IPv6 routes remain installed in kernel.
**Why it happens:** `trigger_fib_sync()` was added at all relevant `handle_peer_down*` paths, but `trigger_fib_sync_v6()` is only added at `handle_update`.
**How to avoid:** Search for every call to `trigger_fib_sync()` in `manager.rs` (lines 660, 756, 905) and add `trigger_fib_sync_v6()` immediately after each one.

### Pitfall 5: NetlinkFibV6 Not Constructed Inside Async Context
**What goes wrong:** `new_connection()` panics or returns an error if called before the Tokio runtime is running.
**Why it happens:** Same constraint as IPv4 `NetlinkFib::new()` — `tokio::spawn(connection)` requires an active runtime.
**How to avoid:** Construct `NetlinkFibV6::new()` inside `Router::run()`, same as IPv4. Add the same panic message commenting that `NET_ADMIN` capability is required.

## Code Examples

Verified patterns from official sources (rtnetlink 0.20 builder source):

### IPv6 Route Install with Global Next-Hop (FIB-01)
```rust
// Source: rtnetlink-0.20.0/src/route/builder.rs impl RouteMessageBuilder<Ipv6Addr>
let route = RouteMessageBuilder::<Ipv6Addr>::new()
    .destination_prefix(prefix.ip(), prefix.prefix())  // Ipv6Addr, u8
    .gateway(gateway)                                   // Ipv6Addr
    .protocol(RouteProtocol::Bgp)
    .build();
self.handle.route().add(route).execute().await
```

### IPv6 Route Install with Link-Local Next-Hop (FIB-03)
```rust
// Source: rtnetlink-0.20.0/src/route/builder.rs impl<T> RouteMessageBuilder<T>
// output_interface() is on the generic impl block — available for Ipv6Addr
let route = RouteMessageBuilder::<Ipv6Addr>::new()
    .destination_prefix(prefix.ip(), prefix.prefix())
    .gateway(gateway)                   // fe80::X
    .output_interface(oif_index)        // RTA_OIF — mandatory for link-local
    .protocol(RouteProtocol::Bgp)
    .build();
self.handle.route().add(route).execute().await
```

### IPv6 Route Deletion (FIB-02)
```rust
// del() uses the same RouteMessage structure as add()
let route = RouteMessageBuilder::<Ipv6Addr>::new()
    .destination_prefix(prefix.ip(), prefix.prefix())
    .gateway(gateway)
    .protocol(RouteProtocol::Bgp)
    .build();
self.handle.route().del(route).execute().await
```

### Link-Local Detection (Stable Rust)
```rust
// is_unicast_link_local() is nightly-only; use prefix check instead
fn is_link_local(addr: Ipv6Addr) -> bool {
    (addr.segments()[0] & 0xffc0) == 0xfe80
}
```

### mockall Mock for FibSinkV6
```rust
// src/fib/mod.rs — same pattern as existing MockFibSink
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait FibSinkV6: Send + 'static {
    async fn add_route_v6(...) -> anyhow::Result<()>;
    async fn del_route_v6(...) -> anyhow::Result<()>;
}
// MockFibSinkV6 generated automatically by mockall::automock
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| IPv4-only FIB (Phase 14-16 era) | Parallel V6 FIB following same pattern | Phase 21 | No IPv4 test regression risk |
| Monolithic FibSink<A> generic | Separate `FibSinkV6` trait | Project convention from v2.1 | Compile-time AF isolation |

## Open Questions

1. **Should NetlinkFibV6 reuse the same `Handle` as NetlinkFib?**
   - What we know: `Handle` is `Clone`, both IPv4 and IPv6 routes go through the same netlink socket. `new_connection()` creates one connection that can handle both AF.
   - What's unclear: Whether sharing a single `Handle` between two concurrent actors (IPv4 FibSyncTask and IPv6 FibSyncTaskV6) has ordering implications.
   - Recommendation: Create a separate `new_connection()` for V6 for simplicity and isolation. Complexity of sharing is not justified at this scale.

2. **Where does `interface_index` live in the snapshot when no peer config exists?**
   - What we know: Phase 22 peers will be IPv6-addressed; peer config currently uses `Ipv4Addr` for `address` field.
   - What's unclear: Whether Phase 21 needs to handle this before Phase 22 changes PeerConfig.
   - Recommendation: Add `interface_index: Option<u32>` to `PeerConfig` now as a `#[serde(default)]` field. Phase 22 will add IPv6 peer addresses — the interface_index field is forward-compatible.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test + tokio-test (via `#[tokio::test]`) |
| Config file | `Cargo.toml` (no separate test config) |
| Quick run command | `cargo test -p openrouter fib` |
| Full suite command | `cargo test -p openrouter` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| FIB-01 | FibSyncTaskV6 reconcile adds new IPv6 route via MockFibSinkV6 | unit | `cargo test -p openrouter fib::task -- v6` | ❌ Wave 0 |
| FIB-01 | FibSyncTaskV6 processes Sync command end-to-end | unit | `cargo test -p openrouter fib::task -- v6` | ❌ Wave 0 |
| FIB-02 | FibSyncTaskV6 reconcile deletes removed IPv6 route | unit | `cargo test -p openrouter fib::task -- v6` | ❌ Wave 0 |
| FIB-02 | RibManager trigger_fib_sync_v6 called on peer_down | unit | `cargo test -p openrouter rib::manager -- v6_fib` | ❌ Wave 0 |
| FIB-03 | add_route_v6 passes oif=Some(idx) for fe80:: gateway | unit | `cargo test -p openrouter fib::task -- v6` | ❌ Wave 0 |
| FIB-03 | add_route_v6 passes oif=None for global IPv6 gateway | unit | `cargo test -p openrouter fib::task -- v6` | ❌ Wave 0 |
| FIB-01+02 | Routes with no next_hop_v6() excluded from V6 snapshot | unit | `cargo test -p openrouter rib::manager -- fib_v6_snapshot` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test -p openrouter fib`
- **Per wave merge:** `cargo test -p openrouter`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/fib/task.rs` — add V6 test module mirroring existing IPv4 tests (7 tests needed)
- [ ] `src/rib/manager.rs` — add V6 FIB snapshot and trigger tests (2-3 tests needed)
- [ ] No new files needed; tests inline in existing modules (project pattern)

*(All gaps are new test functions within existing source files — no new test files needed)*

## Sources

### Primary (HIGH confidence)
- `/home/anh/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rtnetlink-0.20.0/src/route/builder.rs` — verified `output_interface()`, `gateway()`, `destination_prefix()` for `RouteMessageBuilder::<Ipv6Addr>`
- `/home/anh/projects/openrouter/src/fib/mod.rs` — existing `FibSink` trait pattern to mirror
- `/home/anh/projects/openrouter/src/fib/netlink.rs` — existing `NetlinkFib` implementation to mirror
- `/home/anh/projects/openrouter/src/fib/task.rs` — existing `FibSyncTask` + `FibCommand` to mirror
- `/home/anh/projects/openrouter/src/rib/manager.rs` — confirmed `trigger_fib_sync()` call sites (lines 660, 756, 905), `fib_tx: Option<mpsc::Sender<FibCommand>>` field, `with_fib()` builder

### Secondary (MEDIUM confidence)
- RFC 4291 §2.5.6 — link-local addresses are fe80::/10 — confirms `(segments()[0] & 0xffc0) == 0xfe80` check
- Linux `ip route` behavior: `ip -6 route add fe80::1 dev eth0` requires interface scoping — consistent with `RTA_OIF` requirement

### Tertiary (LOW confidence)
- None

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all libraries already in Cargo.toml, confirmed versions
- Architecture: HIGH — builder API verified from source code, patterns confirmed from existing IPv4 impl
- Pitfalls: HIGH — link-local OIF requirement is a known Linux kernel constraint; `is_unicast_link_local()` stability issue verified
- Interface index resolution: MEDIUM — Option A (config field) is straightforward but Phase 22 peer config changes may interact

**Research date:** 2026-03-22
**Valid until:** 2026-04-22 (stable libraries, kernel behavior, project conventions are stable)
