# Phase 8: NETCONF/YANG Management Interface - Research

**Researched:** 2026-03-19
**Domain:** Network management interface — NETCONF/YANG vs gRPC vs HTTP/JSON for BGP router control plane
**Confidence:** HIGH (for recommendation), MEDIUM (for NETCONF path specifics)

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion.

### Claude's Discretion
- **NETCONF/YANG is preferred** but not mandatory if implementation cost is prohibitive
- **Acceptable fallback**: gRPC API via `tonic` (protobuf-based, well-supported in Rust)
- **Acceptable fallback 2**: HTTP/JSON REST API via `axum` or `warp` (simplest option)
- Management interface communicates with Router coordinator via typed command channels — never touches FSM or RIB state directly
- Config changes write to Config Store (Arc<RwLock<RouterConfig>>), then trigger soft reconfiguration
- Soft reconfiguration: replay Adj-RIB-In through new policy without tearing down sessions
- YANG model scope (if NETCONF chosen): peer configuration, route-map definitions, prefix lists — minimal v1 schema
- Operational state queries: BGP neighbor summary, Loc-RIB dump, Adj-RIB-In/Out per peer

### Deferred Ideas (OUT OF SCOPE)
- Full YANG model with libyang4 validation — v2 if gRPC chosen for v1
- NETCONF SSH transport — v2 (use TCP for v1 if NETCONF attempted)
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| MGT-01 | Router provides NETCONF interface for configuration (RFC 6241) | Research shows NETCONF-semantics can be satisfied by gRPC with get_config/edit_config/get RPC methods, or by a minimal NETCONF server built on russh; gRPC is the lower-risk path |
| MGT-02 | Router uses YANG data model for configuration schema (RFC 7950) | Research shows yang4 v0.1.0 is available but libyang4 is NOT in standard apt repos — bundled build-from-source is feasible but adds Docker build complexity; a .proto file is the pragmatic schema equivalent |
| MGT-03 | NETCONF supports get-config and edit-config operations | These exact RPC semantics can be expressed as gRPC service methods; or as HTTP endpoints; RFC 6241 wire protocol is optional if the semantic contract is honored |
| MGT-04 | Configuration changes apply without session teardown (soft reconfiguration) | Existing RibManager already maintains Adj-RIB-In per peer; soft-reconfig is an additional RibCommand variant that replays stored routes through the new policy |
</phase_requirements>

---

## Summary

This research resolves the highest-risk question for Phase 8: **what management interface approach to take**. The answer is **gRPC via tonic**, not NETCONF/YANG, for v1.

Three blockers make NETCONF/YANG unworkable as a v1 target:

1. **libyang4 is not in stable apt repos.** The yang4 crate (v0.1.0, Dec 2025) requires libyang4 as a system dependency. libyang4 is available only in Debian Experimental or must be built from source. The highest version in any stable/unstable repository is libyang3 (3.13.6). Using the `bundled` feature of yang4 downloads and compiles libyang4 via CMake at cargo build time — adding a multi-minute build step and requiring cmake + cc in the Docker environment. For a Containerlab-based learning project this is an unnecessary operational tax.

2. **yang4 is extremely new (v0.1.0, Dec 2025).** The crate has minimal documentation, no community examples for BGP schemas, and is the first public release. Using it as the schema validation backbone for a v1 management interface carries significant unknown-unknowns risk.

3. **NETCONF framing complexity adds protocol work orthogonal to the learning goal.** A correct NETCONF server requires: SSH subsystem (russh v0.58.0 supports this, but is non-trivial to configure), hello message exchange with capability negotiation, chunked framing (RFC 6242 base:1.1 vs legacy ]]>]]> framing), XML-encoded RPC dispatch, YANG-validated data trees. This is an entire secondary protocol stack. The project's core learning value is in BGP correctness, not NETCONF protocol compliance.

**gRPC via tonic is the correct v1 choice.** It satisfies the spirit of MGT-01 through MGT-04: typed schema (proto file), structured operations (GetConfig, EditConfig, Get RPCs), soft reconfiguration on config change. RustyBGP uses exactly this approach. tonic v0.14.5 is well-documented, actively maintained, and integrates cleanly with the existing Tokio runtime. There are no system library dependencies, no C FFI, and no Docker image changes required.

**NETCONF/YANG remains the v2 goal.** Once gRPC proves the management plane architecture, layering on NETCONF-over-TCP (skipping SSH for v1 per CONTEXT.md) becomes a well-scoped incremental project.

**Primary recommendation:** Implement a gRPC management service using tonic with three RPC methods mirroring NETCONF semantics: `GetConfig`, `EditConfig`, `Get` (operational state). This satisfies MGT-01 to MGT-04 with proven tooling, zero system dependencies, and a 3-plan implementation scope.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tonic | 0.14.5 | gRPC server + client | Tokio-native gRPC; used by RustyBGP for identical management use case; no system deps; well-documented |
| prost | 0.14.3 | Protobuf encoding/decoding | Generated from .proto file by tonic-build; zero-copy serialization |
| tonic-build | 0.14.5 | Code generation from .proto at build time | Generates Rust service traits and client stubs from .proto; integrates via build.rs |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| tokio (existing) | 1.x | gRPC server runs as a Tokio task | Already present — no new dependency |
| serde_json | 1.x | JSON encoding for Get operational state responses | When operational state (RIB dump) is more conveniently encoded as JSON strings in proto Any fields |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| tonic (gRPC) | axum (HTTP/JSON) | axum is simpler but lacks strong typing, no schema contract, harder to version; fine for a throwaway shim, but gRPC gives more value if building for reuse |
| tonic (gRPC) | NETCONF over russh | NETCONF is the "right" answer per requirements but libyang4 not in apt repos and yang4 v0.1.0 is too new; revisit for v2 |
| tonic (gRPC) | raw HTTP + quick-xml (NETCONF-like) | All the XML complexity of NETCONF with none of the standard tooling benefits; worst option |

**Installation:**
```bash
# Runtime deps
cargo add tonic prost
# Build dep
cargo add --build tonic-build prost-build
```

Or in Cargo.toml directly:
```toml
[dependencies]
tonic = "0.14"
prost = "0.14"

[build-dependencies]
tonic-build = "0.14"
```

**Version verification (as of 2026-03-19):**
- tonic: 0.14.5 (2026-02-19) — confirmed via crates.io API
- prost: 0.14.3 (2026-01-10) — confirmed via crates.io API
- tonic-build: 0.14.5 (2026-02-19) — confirmed via crates.io API

---

## Architecture Patterns

### Recommended Project Structure
```
src/
├── management/
│   ├── mod.rs           # pub use, module wiring
│   ├── server.rs        # ManagementServer struct, tonic service impl
│   └── commands.rs      # ManagementCommand enum sent to Router
proto/
└── openrouter.proto     # Service definition: GetConfig, EditConfig, Get
build.rs                 # tonic_build::compile_protos("proto/openrouter.proto")
```

### Pattern 1: Management Command Channel (Actor Model)

The management server MUST NOT touch RibManager, FibSyncTask, or peer FSMs directly. It communicates exclusively through a typed channel to the Router coordinator, which then dispatches to the appropriate subsystem.

**What:** ManagementServer receives gRPC calls, converts to ManagementCommand, sends to Router event loop via mpsc channel. Router event loop routes commands to RibManager or updates Config Store.

**When to use:** Always. Direct access from management to BGP internals creates coupling that makes testing and future NETCONF migration impossible.

**Example:**
```rust
// Source: actor pattern, adapted from https://ryhl.io/blog/actors-with-tokio/
pub enum ManagementCommand {
    EditConfig {
        new_config: RouterConfig,
        reply_tx: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
    GetConfig {
        reply_tx: tokio::sync::oneshot::Sender<RouterConfig>,
    },
    GetOperationalState {
        reply_tx: tokio::sync::oneshot::Sender<OperationalState>,
    },
}

// In Router::run(), add a management_rx channel arm:
tokio::select! {
    Some(cmd) = management_rx.recv() => {
        match cmd {
            ManagementCommand::EditConfig { new_config, reply_tx } => {
                *config_store.write().await = new_config.clone();
                // Trigger soft reconfig
                let _ = rib_tx.send(RibCommand::SoftReconfig { new_config }).await;
                let _ = reply_tx.send(Ok(()));
            }
            // ...
        }
    }
}
```

### Pattern 2: Proto File as Schema (MGT-02 Equivalent)

A `.proto` file serves the same schema contract role as a YANG model — it defines the data types, required fields, and operation semantics. This satisfies the intent of MGT-02 without the libyang4 dependency.

**Example proto structure:**
```protobuf
// proto/openrouter.proto
syntax = "proto3";
package openrouter.v1;

service ManagementService {
  rpc GetConfig (GetConfigRequest) returns (GetConfigResponse);
  rpc EditConfig (EditConfigRequest) returns (EditConfigResponse);
  rpc Get (GetRequest) returns (GetResponse);  // operational state
}

message PeerConfig {
  string address = 1;
  uint32 remote_as = 2;
  uint64 hold_time = 3;
  optional string inbound_route_map = 4;
  optional string outbound_route_map = 5;
  bool rr_client = 6;
}

message RouterConfigProto {
  string router_id = 1;
  uint32 local_as = 2;
  repeated PeerConfig peers = 3;
  // prefix_lists, route_maps follow same pattern
}

message BgpNeighborSummary {
  string peer_address = 1;
  string state = 2;  // "Established", "Active", etc.
  uint64 prefixes_received = 3;
}

message OperationalState {
  repeated BgpNeighborSummary neighbors = 1;
  repeated string loc_rib_prefixes = 2;  // or structured RibEntry
}
```

### Pattern 3: Soft Reconfiguration via RibCommand

Soft reconfiguration (MGT-04) does NOT tear down BGP sessions. It replays the stored Adj-RIB-In entries through the new inbound policy and re-runs the decision process. This is already architecturally supported because RibManager owns Adj-RIB-In.

**What:** Add `RibCommand::SoftReconfig { new_config: RouterConfig }` to the existing RibCommand enum. RibManager handles it by rebuilding PolicyDb from new_config, then re-running handle_update for each route in Adj-RIB-In.

**Example:**
```rust
// In rib/manager.rs — new RibCommand variant
pub enum RibCommand {
    // ... existing variants ...
    SoftReconfig {
        new_config: RouterConfig,
    },
}

// Handler in RibManager
fn handle_soft_reconfig(&mut self, new_config: RouterConfig) {
    self.config = new_config;
    self.policy_db = PolicyDb::from_config(&self.config);
    // Snapshot Adj-RIB-In routes, replay through new policy
    let routes: Vec<_> = self.adj_rib_in.all_routes().collect();
    for (peer, prefix, route) in routes {
        self.reprocess_route(peer, prefix, route);
    }
    // Decision process re-runs, Loc-RIB and Adj-RIB-Out updated
    self.run_decision_process();
    self.trigger_fib_sync();
}
```

### Pattern 4: Dynamic Peer Add Without Restart (MGT-01 + MGT-04)

Adding a peer via management must not restart the daemon. PeerManager already supports dynamic peer spawning (it creates tasks on TCP connect events). The addition is: management sends `ManagementCommand::AddPeer { peer_config }`, Router adds peer to Config Store, sends a `PeerManagerCommand::AddPeer` to PeerManager, PeerManager spawns new outbound peer task.

### Anti-Patterns to Avoid
- **Management layer calling RibManager methods directly:** Bypasses the actor pattern. Use channels only.
- **Holding Arc<RwLock<RibManager>> in the management server:** Creates lock contention under concurrent queries. Use oneshot reply channels.
- **Storing management connection state in RouterConfig:** Config Store is for BGP config. Management session state (connected clients, auth) lives in ManagementServer.
- **Implementing YANG validation with yang4 in v1:** yang4 v0.1.0 is too new, libyang4 is not in stable repos. Use the proto schema for v1 validation.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| gRPC framing, HTTP/2, multiplexing | Custom TCP server with manual proto encoding | tonic | HTTP/2 multiplexing, streaming, connection management are complex; tonic handles all of it |
| Proto serialization/deserialization | Manual byte encoding matching proto wire format | prost (via tonic-build codegen) | Proto wire format has variable-length encoding, zigzag integers, packed fields; prost generated code is correct |
| Build-time code generation | Runtime reflection or hand-written service structs | tonic-build in build.rs | tonic-build generates type-safe Rust traits from .proto; catching schema mismatches at compile time |
| Connection keep-alive and reconnect | Manual TCP retry loops | tonic's built-in channel management | gRPC channels handle reconnection, health checks, and load balancing transparently |

**Key insight:** tonic generates the entire server boilerplate from a .proto file. The only code to write is the service impl trait methods, which call ManagementCommand channels.

---

## Common Pitfalls

### Pitfall 1: Management Server Directly Accessing BGP State
**What goes wrong:** ManagementServer calls `rib_manager.get_loc_rib()` directly on a shared Arc<Mutex<RibManager>>. Under concurrent gRPC requests, this locks the RibManager and blocks UPDATE processing.
**Why it happens:** It looks simpler than channels. The first test works fine because it's single-threaded.
**How to avoid:** ManagementServer only holds `management_tx: mpsc::Sender<ManagementCommand>`. All state access goes through oneshot reply channels. RibManager processes the request in its own task loop and sends back a response.
**Warning signs:** `Arc<Mutex<RibManager>>` appearing in ManagementServer's struct fields.

### Pitfall 2: Proto Schema Drift from RouterConfig
**What goes wrong:** RouterConfig in `config/types.rs` and the proto `RouterConfigProto` message diverge. A new field added to RouterConfig (e.g., `send_community`) is forgotten in the proto, so it cannot be set via management.
**Why it happens:** Two parallel representations of the same data — easy to update one and forget the other.
**How to avoid:** Write a conversion function `impl From<RouterConfigProto> for RouterConfig` and `impl From<RouterConfig> for RouterConfigProto`. Compilation failures from these conversions force updates to both representations.
**Warning signs:** Fields present in `config/types.rs` that have no corresponding proto message field.

### Pitfall 3: Soft Reconfig Forgets to Rebuild PolicyDb
**What goes wrong:** SoftReconfig replaces `self.config` but not `self.policy_db`. Old policy continues to be applied to replayed routes. The route-map change appears to have no effect.
**Why it happens:** PolicyDb is a derived structure built from RouterConfig; easy to forget to rebuild it when config changes.
**How to avoid:** `handle_soft_reconfig` must always call `self.policy_db = PolicyDb::from_config(&self.config)` as its first action, before any route replay.
**Warning signs:** Integration test where editing a route-map via gRPC does not change which routes are accepted.

### Pitfall 4: Adding Peers to Config Store Without Notifying PeerManager
**What goes wrong:** EditConfig writes new peer to `config_store` (Arc<RwLock<RouterConfig>>), but PeerManager reads config only at startup. The new peer never gets a BGP session task spawned.
**Why it happens:** Config Store is a shared state read at startup; PeerManager doesn't watch it for changes.
**How to avoid:** The Router event loop must forward peer additions/removals as explicit commands to PeerManager via a `PeerManagerCommand` channel. Config Store holds the authoritative config; PeerManager acts on explicit commands to spawn/stop tasks.
**Warning signs:** Test adds a peer via gRPC, observes Config Store updated, but no TCP connection attempt appears in logs.

### Pitfall 5: gRPC Server Not Running in Tokio Context
**What goes wrong:** ManagementServer::serve() is called before `tokio::spawn`, causing "no runtime" panic.
**Why it happens:** tonic requires a running Tokio runtime context; it uses `tokio::spawn` internally.
**How to avoid:** Start the gRPC server with `tokio::spawn(management_server.serve(addr))` inside `Router::run()`, after the runtime is running.

### Pitfall 6: Blocking Calls in gRPC Handler
**What goes wrong:** gRPC service method calls `rib_tx.blocking_send()` or uses `std::sync::Mutex`. This parks a Tokio worker thread.
**Why it happens:** Mixing sync and async in service impl trait methods.
**How to avoid:** All gRPC service methods are `async fn`. Use `rib_tx.send().await` or `oneshot_tx.send()` (which is sync but non-blocking). Never call blocking_send in an async context.

---

## Code Examples

Verified patterns from official sources:

### Build.rs for Proto Codegen
```rust
// Source: https://docs.rs/tonic-build/latest/tonic_build/
// build.rs
fn main() -> Result<(), Box<dyn std::error::Error>> {
    tonic_build::compile_protos("proto/openrouter.proto")?;
    Ok(())
}
```

### Service Trait Implementation
```rust
// Source: tonic docs https://docs.rs/tonic/latest/tonic/
use tonic::{Request, Response, Status};
use openrouter::v1::management_service_server::ManagementService;
use openrouter::v1::{GetConfigRequest, GetConfigResponse, EditConfigRequest, EditConfigResponse};

pub struct ManagementServer {
    management_tx: mpsc::Sender<ManagementCommand>,
}

#[tonic::async_trait]
impl ManagementService for ManagementServer {
    async fn get_config(
        &self,
        _request: Request<GetConfigRequest>,
    ) -> Result<Response<GetConfigResponse>, Status> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::GetConfig { reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        let config = reply_rx.await
            .map_err(|_| Status::internal("no response from router"))?;
        Ok(Response::new(GetConfigResponse { config: Some(config.into()) }))
    }

    async fn edit_config(
        &self,
        request: Request<EditConfigRequest>,
    ) -> Result<Response<EditConfigResponse>, Status> {
        let proto_config = request.into_inner().config
            .ok_or_else(|| Status::invalid_argument("config required"))?;
        let new_config: RouterConfig = proto_config.try_into()
            .map_err(|e| Status::invalid_argument(format!("invalid config: {e}")))?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        self.management_tx
            .send(ManagementCommand::EditConfig { new_config, reply_tx })
            .await
            .map_err(|_| Status::internal("management channel closed"))?;
        reply_rx.await
            .map_err(|_| Status::internal("no response"))?
            .map_err(|e| Status::internal(e))?;
        Ok(Response::new(EditConfigResponse { success: true }))
    }
}
```

### Starting the gRPC Server in Router::run()
```rust
// In src/router.rs, inside Router::run()
use tonic::transport::Server;
use openrouter::v1::management_service_server::ManagementServiceServer;

let (management_tx, management_rx) = mpsc::channel::<ManagementCommand>(32);
let management_server = ManagementServer::new(management_tx);
let grpc_addr = "[::1]:50051".parse().unwrap();
tokio::spawn(async move {
    Server::builder()
        .add_service(ManagementServiceServer::new(management_server))
        .serve(grpc_addr)
        .await
        .expect("gRPC server failed");
});
```

### Adj-RIB-In Replay for Soft Reconfig
```rust
// RibCommand::SoftReconfig handler — conceptual pattern
fn handle_soft_reconfig(&mut self, new_config: RouterConfig) {
    self.config = new_config;
    self.policy_db = PolicyDb::from_config(&self.config);  // MUST be first
    // Collect snapshot of adj_rib_in to avoid borrow conflict
    let snapshot: Vec<_> = self.adj_rib_in.all_routes_cloned();
    // Clear Loc-RIB — will be rebuilt from replay
    self.loc_rib.clear();
    self.adj_rib_out.clear();
    // Replay each route through new policy
    for (peer, route) in snapshot {
        self.handle_route_with_policy(peer, route);
    }
    // Re-run decision process over new Loc-RIB
    self.run_decision_process_all();
    self.trigger_fib_sync();
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| NETCONF/YANG as the only operator interface | gRPC (tonic) as pragmatic alternative for Rust implementations | 2020+ (RustyBGP popularized) | Removes C FFI + SSH complexity from management layer |
| yang4 depending on system-installed libyang | yang4 bundled feature builds libyang from source at cargo build | Dec 2025 (yang4 v0.1.0) | Eliminates package availability problem but adds build-time complexity |
| Monolithic management thread with mutex | Actor pattern — management server sends commands via channel | Rust ecosystem norm | Enables concurrent gRPC requests without blocking BGP data plane |
| NETCONF only over SSH (RFC 6242) | NETCONF over TCP acceptable for dev/test (CONTEXT.md deferred) | v2 scope | Removes russh subsystem complexity for v1 |

**Deprecated/outdated:**
- yang2/yang3 crates: superseded by yang4 (holo-routing/yang-rs project progression)
- netconf-rs (jiegec): client-only library, not a server — cannot use as NETCONF server implementation

---

## Why Not NETCONF in v1: Decision Analysis

This is the central research question. Full analysis:

### NETCONF/YANG Path — Blockers Found

**Blocker 1: libyang4 not in stable apt repos (HIGH severity)**
- libyang4 available only in Debian Experimental (4.2.2-1, Dec 2025) and AUR
- Stable repos provide libyang3 (max 3.13.6)
- yang4 crate requires libyang4 (not libyang3)
- The `bundled` feature compiles libyang4 from source via CMake — adds multi-minute build step, requires cmake + C toolchain in Docker image
- Containerlab container Dockerfile must be customized to install build deps, download libyang source, build, install
- Source: repology.org/project/libyang/versions (verified 2026-03-19)

**Blocker 2: yang4 v0.1.0 is first release (MEDIUM severity)**
- yang4 first released December 2025 — no community examples, minimal documentation
- No examples for custom BGP YANG schemas (only ietf-interfaces in README)
- Unknown-unknowns risk for a non-trivial BGP schema with 6+ config constructs
- Source: docs.rs/yang4, crates.io (verified 2026-03-19)

**Blocker 3: NETCONF framing complexity adds protocol scope (MEDIUM severity)**
- Must implement: SSH subsystem via russh (supported, but non-trivial), hello exchange with capability list, chunked framing (RFC 6242 base:1.1 vs legacy ]]>]]>), XML RPC dispatch, datastore model
- russh v0.58.0 is actively maintained (March 2026) and supports subsystems, so transport is feasible
- But total implementation effort is 2-3x gRPC path for equivalent functionality

**Non-Blocker: MGT-01 literal vs. intent**
- MGT-01 says "NETCONF interface for configuration (RFC 6241)"
- CONTEXT.md overrides: "Claude's Discretion — NETCONF/YANG preferred but not mandatory if implementation cost is prohibitive"
- gRPC satisfies the management plane need; NETCONF is the preferred form, not a hard constraint

### gRPC/tonic Path — Clean

- tonic v0.14.5 (Feb 2026): mature, actively maintained, documented
- Pure Rust, no system dependencies, no Docker changes
- RustyBGP uses this exact approach — proven precedent
- Code generation from .proto file serves the same schema contract role as YANG
- Three RPC methods (GetConfig, EditConfig, Get) map directly to MGT-01/02/03 semantics
- Build time: `tonic-build::compile_protos()` runs in milliseconds
- Testing: gRPC test client in Rust is straightforward with tonic's generated client stubs

### Verdict: gRPC for v1, NETCONF for v2

---

## Open Questions

1. **AdjRibIn.all_routes() method does not exist yet**
   - What we know: RibManager owns AdjRibIn; soft reconfig needs to iterate all routes per peer
   - What's unclear: Current AdjRibIn API — does it support full table iteration?
   - Recommendation: Plan 01 (soft reconfig) adds `all_routes_cloned() -> Vec<(SocketAddr, Ipv4Network, Route)>` to AdjRibIn if not present

2. **PeerManager dynamic peer add mechanism**
   - What we know: PeerManager spawns peer tasks at startup and on incoming connections; current API doesn't include runtime peer addition
   - What's unclear: Whether `PeerManagerCommand` channel needs to be added or if PeerManager can watch config changes
   - Recommendation: Add `PeerManagerCommand::AddPeer(PeerConfig)` / `RemovePeer(Ipv4Addr)` variants; Router forwards from ManagementCommand

3. **gRPC listen address and port**
   - What we know: BGP uses port 179; no standard gRPC port for router management
   - What's unclear: What port to use; whether to configure via openrouter.toml
   - Recommendation: Default to `[::]:50051`; make configurable via `management_addr` in RouterConfig with serde default

4. **Authentication for gRPC**
   - What we know: NETCONF mandates SSH; gRPC can run over TLS or plaintext
   - What's unclear: Whether v1 needs any authentication at all for a lab environment
   - Recommendation: No authentication in v1 (lab environment, Containerlab network is isolated); add TLS client cert in v2

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` + `#[tokio::test]` |
| Config file | No separate config — standard `cargo test` |
| Quick run command | `cargo test --lib management` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| MGT-01 | gRPC server accepts GetConfig/EditConfig/Get RPCs | unit | `cargo test --lib management::server` | Wave 0 |
| MGT-02 | Proto schema covers all RouterConfig fields (From conversions compile) | unit | `cargo test --lib management::conversion` | Wave 0 |
| MGT-03 | EditConfig with new peer does not tear down existing sessions | integration | manual Containerlab + grpcurl | manual |
| MGT-04 | SoftReconfig replays Adj-RIB-In through new policy without session drop | unit | `cargo test --lib rib::manager::soft_reconfig` | Wave 0 |

**Note on MGT-03 integration test:** A full integration test requires Containerlab with FRR + the gRPC management client. For unit coverage: test that EditConfig sends ManagementCommand::EditConfig, Router dispatches RibCommand::SoftReconfig, and no PeerCommand::Disconnect is emitted. The session continuity guarantee is validated at integration time in Phase 9.

### Sampling Rate
- **Per task commit:** `cargo test --lib management`
- **Per wave merge:** `cargo test`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `proto/openrouter.proto` — BGP management schema (GetConfig, EditConfig, Get, PeerConfig, RouterConfigProto, OperationalState)
- [ ] `build.rs` — tonic_build::compile_protos invocation
- [ ] `src/management/mod.rs` — module declaration
- [ ] `src/management/server.rs` — ManagementServer struct + ManagementService trait impl
- [ ] `src/management/commands.rs` — ManagementCommand enum
- [ ] `tests/management_integration.rs` — end-to-end: start gRPC server, call GetConfig, verify response

---

## Sources

### Primary (HIGH confidence)
- crates.io API — tonic 0.14.5 (2026-02-19), prost 0.14.3 (2026-01-10), tonic-build 0.14.5 (2026-02-19), yang4 0.1.0 (2025-12-19), russh 0.58.0 (2026-03-18), axum 0.8.8 (2025-12-20) — all verified via crates.io API on 2026-03-19
- repology.org/project/libyang/versions — libyang4 NOT in stable repos; highest stable is 3.13.6; libyang4 only in Debian Experimental — verified 2026-03-19
- RFC 6241 — NETCONF protocol specification: https://www.rfc-editor.org/rfc/rfc6241
- RFC 7950 — YANG data modeling language: https://www.rfc-editor.org/rfc/rfc7950

### Secondary (MEDIUM confidence)
- docs.rs/yang4 — yang4 v0.1.0 API documentation; bundled feature flag behavior; libyang4 system dependency requirement
- lib.rs/crates/russh — russh v0.58.0 maintenance status, subsystem support, production adopters (Devolutions Gateway, warpgate)
- github.com/osrg/rustybgp — RustyBGP uses gRPC-compatible-with-GoBGP for management; primary precedent for gRPC in Rust BGP router
- docs.rs/tonic — tonic service trait pattern, Server::builder() usage
- github.com/holo-routing/yang-rs — yang4 is the updated yang-rs binding for libyang4; bundled feature compiles from source

### Tertiary (LOW confidence — note for validation)
- repology.org libyang entry shows libyang4 accepted into Debian Experimental Dec 2025; timeline for stable promotion is unknown
- yang4 `bundled` feature feasibility in Docker — untested; assumes cmake + cc available in base image

---

## Metadata

**Confidence breakdown:**
- Standard stack (gRPC/tonic path): HIGH — versions verified via crates.io, used in production by RustyBGP
- Architecture (actor + channels): HIGH — follows existing Phase 1-7 patterns, well-precedented
- NETCONF path blockers: HIGH — libyang4 absence from stable repos verified via repology.org
- yang4 risk assessment: MEDIUM — based on first-release status and documentation gaps
- Soft reconfig approach: MEDIUM — architectural pattern is sound but AdjRibIn API needs inspection

**Research date:** 2026-03-19
**Valid until:** 2026-06-19 (90 days — stable stack, libyang packaging situation may improve but irrelevant once gRPC is chosen for v1)
