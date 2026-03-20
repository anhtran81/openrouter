---
phase: 04-fib-and-packet-forwarding
verified: 2026-03-19T09:00:00Z
status: human_needed
score: 9/10 must-haves verified
re_verification: false
human_verification:
  - test: "Deploy Containerlab topology, run 'ip route show' on OpenRouter container after BGP sessions establish with FRR peers"
    expected: "FRR-advertised prefixes appear in the kernel route table (e.g., 'via 10.0.1.1 dev eth0' entries for FRR customer prefixes)"
    why_human: "Netlink syscalls require a running Linux kernel with NET_ADMIN capability and a live network topology; cannot verify programmatically"
  - test: "From a client container (or FRR peer), ping a prefix advertised by the far-side FRR peer through OpenRouter"
    expected: "Ping succeeds — packets are forwarded through OpenRouter's kernel FIB populated by BGP routes"
    why_human: "End-to-end packet forwarding requires a running Containerlab topology with forwarding enabled; the 04-03-SUMMARY.md checkpoint was 'auto-approved' but carries no human confirmation evidence"
  - test: "Bring down one FRR peer BGP session (or stop FRR), then run 'ip route show' on OpenRouter"
    expected: "Routes learned from that peer disappear from 'ip route show' within one hold-timer period (default 90s)"
    why_human: "BGP peer-down route withdrawal from kernel FIB requires live timing behavior with a real Netlink socket"
---

# Phase 4: FIB and Packet Forwarding Verification Report

**Phase Goal:** Install best-path routes into the Linux kernel FIB via Netlink so packets are actually forwarded — turning a BGP speaker into a router.
**Verified:** 2026-03-19
**Status:** human_needed (all automated checks passed; Containerlab end-to-end forwarding needs human confirmation)
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | FibSyncTask sends add_route for new prefixes in snapshot | VERIFIED | `reconcile_adds_new_route` and `reconcile_updates_gateway_on_change` tests pass; reconcile() logic in src/fib/task.rs lines 47-53 |
| 2 | FibSyncTask sends del_route for prefixes removed from snapshot | VERIFIED | `reconcile_deletes_removed_route` test passes; two-pass diff in task.rs lines 56-66 |
| 3 | FIB add/del failure is logged and does not abort the reconcile loop | VERIFIED | `reconcile_continues_on_add_failure` and `reconcile_continues_on_del_failure` tests pass; `tracing::warn!` on error + loop continues (task.rs lines 49-51, 64-66) |
| 4 | Routes with next-hop outside connected_prefixes are excluded from FIB snapshot with warning | VERIFIED | `fib_sync_excludes_unreachable_next_hop` and `fib_sync_excludes_route_without_next_hop` tests pass; `build_fib_snapshot()` in manager.rs lines 64-81 with `tracing::warn!` |
| 5 | RibManager triggers FIB sync after handle_update (once, not per-NLRI) | VERIFIED | `fib_sync_triggered_after_handle_update` test passes; `trigger_fib_sync()` called as last line of `handle_update()` at manager.rs line 201 |
| 6 | RibManager triggers FIB sync after handle_peer_down | VERIFIED | `fib_sync_triggered_after_peer_down` test passes; `trigger_fib_sync()` called as last line of `handle_peer_down()` at manager.rs line 228 |
| 7 | NetlinkFib.add_route calls rtnetlink RouteMessageBuilder for RTM_NEWROUTE | VERIFIED | src/fib/netlink.rs lines 25-38; `RouteMessageBuilder::<Ipv4Addr>::new().destination_prefix().gateway().build()` then `handle.route().add(route).execute().await` |
| 8 | NetlinkFib.del_route calls rtnetlink RouteHandle for RTM_DELROUTE | VERIFIED | src/fib/netlink.rs lines 41-55; same builder pattern, `handle.route().del(route).execute().await` |
| 9 | Router::run() spawns FibSyncTask with NetlinkFib and passes fib_tx to RibManager | VERIFIED | src/router.rs lines 23-32; `NetlinkFib::new()`, `FibSyncTask::new(fib_rx, netlink_fib)`, `RibManager::new(...).with_fib(fib_tx)` |
| 10 | BGP routes from FRR appear in Linux kernel FIB and ping succeeds end-to-end | NEEDS HUMAN | Containerlab validation not confirmed; 04-03-SUMMARY.md checkpoint was "auto-approved" with no human evidence |

**Score:** 9/10 truths verified

---

## Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/fib/mod.rs` | FibSink trait definition; pub re-exports | VERIFIED | FibSink with async_trait + `#[cfg_attr(test, mockall::automock)]`; `pub use task::{FibCommand, FibSyncTask}`; `pub mod netlink` declared |
| `src/fib/task.rs` | FibSyncTask Tokio actor, FibCommand enum, reconcile() logic with 7 unit tests | VERIFIED | All 7 tests present and passing; reconcile() implements add-on-new, add-on-gateway-change, delete-on-removal, error-continue semantics |
| `src/fib/netlink.rs` | NetlinkFib implementing FibSink via rtnetlink 0.20 | VERIFIED | NetlinkFib struct with Handle; add_route and del_route using RouteMessageBuilder; async_trait applied |
| `src/rib/manager.rs` | fib_tx field, build_fib_snapshot(), trigger_fib_sync() methods | VERIFIED | fib_tx: Option<mpsc::Sender<FibCommand>>; with_fib() builder; build_fib_snapshot() with connected-prefix filter; trigger_fib_sync() at end of both handle methods; 6 fib_sync_* tests |
| `src/config/types.rs` | connected_prefixes field on RouterConfig | VERIFIED | `pub connected_prefixes: Vec<Ipv4Network>` with `#[serde(default)]` at line 18 |
| `src/router.rs` | FibSyncTask spawning + RibManager wiring with fib_tx | VERIFIED | NetlinkFib::new(), FibSyncTask::new(fib_rx, netlink_fib), tokio::spawn(fib_task.run()), RibManager::new(...).with_fib(fib_tx) |
| `Cargo.toml` | rtnetlink = "0.20" in [dependencies] | VERIFIED | Line 26: `rtnetlink = "0.20"` |

---

## Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/fib/task.rs` | `src/fib/mod.rs` | `FibSink` generic bound on `FibSyncTask<F: FibSink>` | VERIFIED | task.rs line 18: `pub struct FibSyncTask<F: FibSink>` |
| `src/fib/task.rs` | `MockFibSink` | `#[cfg_attr(test, mockall::automock)]` on FibSink trait | VERIFIED | mod.rs line 9; 7 tests use `MockFibSink::new()` |
| `src/rib/manager.rs` | `src/fib/task.rs` | `fib_tx: Option<mpsc::Sender<FibCommand>>` | VERIFIED | manager.rs line 38: `fib_tx: Option<mpsc::Sender<FibCommand>>`; with_fib() at line 57 |
| `src/rib/manager.rs` | `src/config/types.rs` | `self.config.connected_prefixes` for next-hop reachability | VERIFIED | manager.rs line 69: `self.config.connected_prefixes.iter().any(|net| net.contains(nh))` |
| `src/fib/netlink.rs` | `rtnetlink::RouteMessageBuilder` | `RouteMessageBuilder::<Ipv4Addr>::new()...build()` | VERIFIED | netlink.rs lines 26-29 (add_route) and 43-46 (del_route) |
| `src/router.rs` | `src/fib/task.rs` | `FibSyncTask::new(fib_rx, NetlinkFib::new()?)` | VERIFIED | router.rs lines 23-27 |
| `src/router.rs` | `src/rib/manager.rs` | `RibManager::new(rx, config).with_fib(fib_tx)` | VERIFIED | router.rs lines 31-32 |
| `src/router.rs` | `src/fib/netlink.rs` | `NetlinkFib::new()` called inside async `Router::run()` | VERIFIED | router.rs line 23 |

---

## Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| FWD-01 | 04-01, 04-02 | Router programs learned routes into Linux kernel FIB via netlink | SATISFIED | NetlinkFib.add_route calls RTM_NEWROUTE via rtnetlink 0.20; FibSyncTask reconcile drives adds; RibManager sends Sync after each handle_update |
| FWD-02 | 04-01, 04-02 | Router removes withdrawn routes from kernel FIB | SATISFIED | FibSyncTask delete pass (task.rs lines 56-66) removes prefixes absent from new snapshot; handle_peer_down triggers Sync with pruned snapshot; `reconcile_deletes_removed_route` and `fib_sync_triggered_after_peer_down` tests pass |
| FWD-03 | 04-01, 04-02 | Router validates next-hop reachability before FIB installation | SATISFIED | `build_fib_snapshot()` checks each next-hop against `connected_prefixes`; unreachable next-hops excluded with `tracing::warn`; 2 tests verify exclusion behavior |
| FWD-04 | 04-03 | Router forwards packets end-to-end through the kernel based on installed routes | NEEDS HUMAN | Router wiring is complete and compiles; Containerlab `ip route show` + `ping` validation not confirmed by a human |
| FWD-05 | 04-01 | Router logs FIB installation failures with reason | SATISFIED | `tracing::warn!(%prefix, %gateway, error=%e, "FIB add failed")` in task.rs line 50; similar for del at line 65; `reconcile_continues_on_add_failure` and `reconcile_continues_on_del_failure` confirm both warn and continue |

---

## Anti-Patterns Found

None. The following checks found no issues:

- No TODO/FIXME/HACK/PLACEHOLDER comments in any phase files
- No stub implementations (return null / return {} / return [])
- No empty handlers (onClick={() => {}} equivalent)
- No API routes returning static responses
- All wiring is live: FibSyncTask spawned, fib_tx passed to RibManager, RibManager spawned with .run()

---

## Human Verification Required

### 1. Kernel FIB Population via ip route show

**Test:** Deploy the Phase 3/4 Containerlab topology. Ensure `connected_prefixes` in `openrouter.toml` lists the /30 subnets linking OpenRouter to each FRR peer. Start the topology with `containerlab deploy`. Wait ~10 seconds for BGP sessions to establish. On the OpenRouter container, run `ip route show`.

**Expected:** FRR-advertised customer prefixes appear in the kernel route table with the FRR peer's interface IP as gateway (e.g., `10.20.0.0/24 via 10.0.1.1 dev eth0` or similar based on the addressing scheme in labs/topology-plan.md).

**Why human:** Netlink syscalls require a running Linux kernel with NET_ADMIN capability. The production code path through NetlinkFib has no unit tests by design — it is validated only via Containerlab. The 04-03 checkpoint was auto-approved in the summary without recorded human observation.

### 2. End-to-End Packet Forwarding via ping

**Test:** With BGP routes installed (verified in test 1 above), from a client container or FRR peer container, ping a prefix that is reachable only through OpenRouter's kernel FIB.

**Expected:** Ping succeeds — RTT responses arrive, indicating the Linux kernel is using the installed BGP routes to forward packets through OpenRouter.

**Why human:** Packet forwarding behavior requires a live Containerlab topology with IP forwarding enabled on the OpenRouter container. Cannot be verified with grep or compilation.

### 3. Route Withdrawal on Peer Down

**Test:** With routes installed (test 1 above), stop one FRR peer (or kill its BGP session). Watch OpenRouter logs for "session down" and "FIB del" messages. After one hold-timer period (up to 90 seconds), run `ip route show` on OpenRouter.

**Expected:** Routes learned from the downed FRR peer are absent from `ip route show`. OpenRouter logs show `trigger_fib_sync` activity but no "FIB del failed" errors.

**Why human:** Live BGP hold-timer expiry and real RTM_DELROUTE kernel operations require a running topology.

---

## Test Results Summary

```
cargo test --lib fib:
  13 tests, 0 failures — all 7 fib::task tests + 6 rib::manager fib_sync_* tests pass

cargo test --lib rib::manager:
  19 tests, 0 failures — 6 new fib_sync_* tests + 13 pre-existing manager tests pass

cargo test --lib (full suite):
  176 tests, 0 failures — zero regressions across all modules

cargo build:
  Finished (dev profile) — binary compiles with warnings only (dead_code in SessionHandle fields, unrelated to Phase 4)
```

---

## Gaps Summary

No gaps in the automated portion. All code artifacts exist, are substantive, and are wired:

- The FIB reconcile engine (Plans 01 and 02) is fully implemented and tested against MockFibSink.
- NetlinkFib wraps the rtnetlink 0.20 API correctly and compiles.
- RibManager is wired to FibSyncTask via fib_tx; both handle_update and handle_peer_down trigger FIB sync.
- Router::run() assembles the full actor chain: NetlinkFib → FibSyncTask → RibManager → PeerManager.

The only outstanding item is human confirmation of FWD-04 (end-to-end packet forwarding in Containerlab), which was documented as auto-approved in 04-03-SUMMARY.md without recorded human observation evidence. The structural preconditions for FWD-04 are all in place.

---

_Verified: 2026-03-19_
_Verifier: Claude (gsd-verifier)_
