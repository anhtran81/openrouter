---
phase: 08-netconf-yang-management-interface
plan: "01"
subsystem: api
tags: [tonic, prost, grpc, protobuf, management, rib]

# Dependency graph
requires:
  - phase: 07-route-reflector
    provides: AdjRibIn with per-peer tables, RouterConfig with cluster_id
  - phase: 02-update-parsing-rib-pipeline
    provides: Route type with Clone derive, AdjRibIn insert/withdraw/peer_routes API
provides:
  - gRPC ManagementService proto schema (GetConfig, EditConfig, Get RPCs)
  - ManagementCommand enum with oneshot reply channels for all three RPCs
  - ManagementServer tonic stub implementing ManagementService trait
  - AdjRibIn::all_routes_cloned() for soft-reconfig replay
  - router_config_to_proto / router_config_from_proto conversion helpers
affects:
  - 08-02 (soft-reconfig replay uses all_routes_cloned; ManagementCommand handler in RibManager)
  - 08-03 (Router::run() wires ManagementServer into tokio task with tonic serve)

# Tech tracking
tech-stack:
  added:
    - tonic 0.14 (gRPC server framework)
    - tonic-prost 0.14 (ProstCodec runtime, required by tonic 0.14 generated code)
    - prost 0.14 (protobuf message encoding/decoding)
    - tonic-prost-build 0.14 (build-time proto codegen)
    - protobuf-compiler (system protoc binary, installed via apt)
  patterns:
    - proto schema first — gRPC schema checked into source (proto/openrouter.proto)
    - build.rs for proto codegen at compile time via tonic_prost_build::compile_protos
    - ManagementCommand channel pattern — gRPC handler sends command to router actor, awaits oneshot reply
    - Separation of concerns — ManagementServer holds only management_tx, no direct RIB access

key-files:
  created:
    - proto/openrouter.proto
    - build.rs
    - src/management/mod.rs
    - src/management/commands.rs
    - src/management/server.rs
  modified:
    - Cargo.toml
    - src/lib.rs
    - src/rib/adj_rib_in.rs

key-decisions:
  - "tonic-prost-build replaces tonic-build compile_protos — tonic 0.14 split Prost integration into separate crate"
  - "tonic-prost runtime dep required — generated code references tonic_prost::ProstCodec at runtime"
  - "protoc installed via apt — tonic-prost-build requires system protoc binary (not bundled)"
  - "ManagementServer holds only management_tx — no RIB or RibManager access per plan requirement"
  - "prefix_lists and route_maps not in proto v1 — set via TOML only, zeroed out in router_config_from_proto"

patterns-established:
  - "ManagementCommand pattern: each gRPC method creates oneshot channel, sends command to router, awaits reply"
  - "Proto conversion helpers as pub fns in server.rs — enables testing conversion logic independently"

requirements-completed:
  - MGT-01
  - MGT-02

# Metrics
duration: 15min
completed: 2026-03-19
---

# Phase 8 Plan 01: NETCONF/YANG Management Interface Scaffold Summary

**gRPC management interface scaffold with tonic 0.14, proto schema for ManagementService (GetConfig/EditConfig/Get), ManagementCommand actor channel, and AdjRibIn::all_routes_cloned() for soft-reconfig replay**

## Performance

- **Duration:** ~15 min
- **Started:** 2026-03-19T10:35:00Z
- **Completed:** 2026-03-19T10:50:00Z
- **Tasks:** 3
- **Files modified:** 8

## Accomplishments

- Added `all_routes_cloned()` to `AdjRibIn` returning `Vec<(SocketAddr, Ipv4Network, Route)>` owned clones across all peers — enables soft-reconfig replay in Plan 02
- Defined `proto/openrouter.proto` with full ManagementService schema (3 RPCs, 9 message types) compiled at build time via tonic-prost-build
- Created management module with `ManagementCommand` enum (3 variants with oneshot reply channels) and `ManagementServer` tonic stub
- Implemented `router_config_to_proto` / `router_config_from_proto` covering all RouterConfig fields

## Task Commits

Each task was committed atomically:

1. **Task 1: all_routes_cloned() to AdjRibIn** - `cf4967f` (feat)
2. **Task 2: tonic/prost deps and proto schema** - `d4abe4d` (feat)
3. **Task 3: Management module ManagementCommand and ManagementServer stub** - `34db7ff` (feat)

## Files Created/Modified

- `src/rib/adj_rib_in.rs` - Added `all_routes_cloned()` method and 3 unit tests
- `proto/openrouter.proto` - ManagementService gRPC schema with all message types
- `build.rs` - Proto codegen trigger via `tonic_prost_build::compile_protos`
- `Cargo.toml` - Added tonic 0.14, tonic-prost 0.14, prost 0.14, tonic-prost-build 0.14 build dep
- `src/management/commands.rs` - ManagementCommand enum + OperationalState struct
- `src/management/server.rs` - ManagementServer struct + tonic service impl + conversion helpers
- `src/management/mod.rs` - Module re-exports
- `src/lib.rs` - Added `pub mod management`

## Decisions Made

- **tonic-prost-build instead of tonic-build**: tonic 0.14 split the Prost codec integration into a separate crate; `compile_protos` lives in `tonic-prost-build`, not `tonic-build`
- **tonic-prost runtime dep**: The generated proto code references `tonic_prost::ProstCodec` at runtime, so `tonic-prost` must be in `[dependencies]`, not just `[build-dependencies]`
- **protoc installed via apt**: `tonic-prost-build` requires the system `protoc` binary (not bundled); installed `protobuf-compiler` package
- **ManagementServer holds only management_tx**: No direct RIB or RibManager access per plan design — all data retrieval goes through the command channel
- **prefix_lists and route_maps zeroed in from_proto**: Not included in proto v1; these stay TOML-only for v1 as plan specified

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] tonic-prost-build and tonic-prost required instead of tonic-build**
- **Found during:** Task 2 (tonic/prost dependencies)
- **Issue:** Plan specified `tonic-build = "0.14"` in `[build-dependencies]` with `tonic_build::compile_protos`, but tonic 0.14 moved Prost integration to `tonic-prost-build`; additionally the generated code references `tonic_prost::ProstCodec` at runtime requiring `tonic-prost` in `[dependencies]`
- **Fix:** Added `tonic-prost-build` to `[build-dependencies]`, `tonic-prost` to `[dependencies]`, updated build.rs to use `tonic_prost_build::compile_protos`; also installed `protobuf-compiler` system package for `protoc`
- **Files modified:** `Cargo.toml`, `build.rs`
- **Verification:** `cargo build` succeeds; proto types generated and usable via `tonic::include_proto!`
- **Committed in:** `d4abe4d` and `34db7ff`

---

**Total deviations:** 1 auto-fixed (blocking — library API change in tonic 0.14 split)
**Impact on plan:** Necessary correction for tonic 0.14 crate split. No scope creep. All plan requirements met.

## Issues Encountered

- tonic 0.14 split Prost integration: `compile_protos` moved to `tonic-prost-build`; runtime codec `ProstCodec` lives in `tonic-prost` — both required separately
- `protoc` system binary not present on this machine; needed `sudo apt install protobuf-compiler`

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- Plan 02 can implement RibManager `ManagementCommand` handler using `all_routes_cloned()` for soft-reconfig replay
- Plan 03 can wire `ManagementServer` into `Router::run()` as a tokio task with tonic `serve()`
- All 229 tests pass (225 pre-existing + 3 all_routes_cloned + 1 management server construction)

## Self-Check: PASSED

All key files exist and all commits verified.

---
*Phase: 08-netconf-yang-management-interface*
*Completed: 2026-03-19*
