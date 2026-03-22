# Phase 21: FIB IPv6 Sync - Context

**Gathered:** 2026-03-22
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase extends the FIB sync layer for IPv6: a `FibSinkV6` trait with `add_route_v6`/`del_route_v6` using `Ipv6Network`/`Ipv6Addr`, a `NetlinkFibV6` implementation using `RouteMessageBuilder::<Ipv6Addr>` with `RTA_OIF` for link-local next-hops, a `FibSyncTaskV6` actor with `FibCommandV6::Sync`, and wiring from `RibManager` LocRibV6 changes to the V6 FIB channel.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- Whether to create separate `FibSinkV6` trait or extend `FibSink` (recommendation: separate parallel trait per project convention)
- How to resolve link-local next-hops to interface index for `RTA_OIF` (need interface lookup or config)
- Whether `FibSyncTaskV6` is a separate actor or combined with IPv4 FibSyncTask
- How LocRibV6 changes trigger FIB sync (channel from RibManager to FibSyncTaskV6)
- How to handle the `interface_index` needed for link-local routes (config or runtime lookup)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/fib/mod.rs` — `FibSink` trait with `add_route`/`del_route`, `MockFibSink` via mockall
- `src/fib/netlink.rs` — `NetlinkFib` using `rtnetlink::RouteMessageBuilder::<Ipv4Addr>` with `.gateway()` and `.protocol(Bgp)`
- `src/fib/task.rs` — `FibSyncTask<F: FibSink>` actor with diff-based reconciliation, `FibCommand::Sync(HashMap)`
- `src/router.rs` — Creates `NetlinkFib`, `FibSyncTask`, and wires the channel
- `src/rib/manager.rs` — Sends `FibCommand::Sync` snapshots after best-path changes

### Established Patterns
- FIB operations abstracted behind trait for testability (mockall)
- Snapshot-based reconciliation (diff against `last_pushed`)
- Actor pattern with mpsc channel from RibManager
- rtnetlink 0.20 with RouteMessageBuilder for kernel route management

### Integration Points
- `FibSinkV6` trait needs `add_route_v6(prefix: Ipv6Network, gateway: Ipv6Addr, oif: u32)` with interface index for link-local
- `NetlinkFibV6` needs `RouteMessageBuilder::<Ipv6Addr>` with optional `RTA_OIF`
- `FibSyncTaskV6` needs its own channel from RibManager
- `Router::run()` needs to create and spawn the V6 FIB actor
- `RibManager` needs to send V6 FIB snapshots when LocRibV6 changes

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
