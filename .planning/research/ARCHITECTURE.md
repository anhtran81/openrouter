# Architecture Patterns: Software BGP Router in Rust

**Domain:** Software BGP Router (Rust)
**Researched:** 2026-03-19
**Overall Confidence:** HIGH

---

## Executive Summary

Every production software router separates three planes: management (configuration and monitoring), control (routing protocol logic), and data (packet forwarding). For a Rust BGP implementation targeting ISP-scale correctness, the right architecture is a single-process multi-task design using Tokio async tasks as actors — one actor per BGP peer, plus a central RIB manager actor, plus a FIB sync task. This maps cleanly to how FRRouting structures its BGP daemon (three pthreads: main, I/O, keepalives) while taking advantage of Rust's ownership model to avoid the class of bugs FRR encounters in C.

BIRD, FRR, GoBGP, and RustyBGP all converge on the same core decomposition: session state machine, route tables (Adj-RIB-In / Loc-RIB / Adj-RIB-Out), a decision process, and a kernel interface. The differences are implementation language and concurrency model, not fundamental architecture. This design follows the same model.

---

## How Reference Implementations Are Structured

### FRRouting (FRR)

**Process model:** Multi-process suite. Each protocol (bgpd, ospfd, isisd, etc.) runs as a separate OS process. A central broker daemon called Zebra collects routes from all protocol daemons and manages the RIB-to-FIB transition. Daemons communicate with Zebra over Unix domain sockets using a custom protocol (ZAPI).

**BGP daemon (bgpd) internals:** Three POSIX threads:
1. **Main thread** — drives all BGP protocol logic via an event loop (`lib/event.c`). Handles peer state machines, route processing, timers, and peering connections.
2. **I/O thread** — dedicated to packet read/write so network I/O does not block protocol processing.
3. **Keepalives thread** — generates periodic KEEPALIVE messages to all established peers without threadmaster overhead.

**Event loop:** Every FRR daemon runs a threadmaster (`struct event_loop`). Tasks are scheduled as READ, WRITE, TIMER, or EVENT. The loop calls `event_fetch()` (priority: events > timers > I/O) then `event_call()`. Inter-thread communication works by scheduling tasks on another thread's threadmaster — essentially typed message passing without explicit queues.

**RIB/FIB separation:** Protocol daemons install routes into Zebra's RIB. Zebra selects winners by administrative distance and pushes the FIB to the Linux kernel via Netlink (RTM_NEWROUTE/RTM_DELROUTE). The RIB stores all routes from all protocols; the FIB is the winning subset.

**Management plane:** YANG-modeled northbound API. Callbacks are protocol-agnostic — the same YANG callback works for NETCONF, RESTCONF, gRPC, or CLI. Uses libyang for YANG schema and instance data management.

**Lesson for OpenRouter:** FRR's 3-thread BGP model maps directly to Tokio's task model. The separation of I/O thread from protocol processing thread prevents keepalive starvation under heavy UPDATE load — replicate this by keeping the TCP socket I/O and the FSM event processing in the same task but using `tokio::select!` to interleave them, and by treating keepalive generation as a separate timer future.

### BIRD Internet Routing Daemon

**Process model:** Single process (all protocols in one daemon). Historically single-threaded with an event-driven scheduler. BIRD 3.0 (released December 2024) added cooperative multithreading enabling 5000+ BGP peers while maintaining the event-driven core.

**Core architecture:**
- A central routing table (or multiple tables for policy routing)
- Protocol modules import routes into and export routes from tables
- A filter engine (BIRD's own language) applied on import/export
- Event scheduler — protocol FSMs are triggered by network events and timers; long computations are split into segments linked by events to prevent CPU starvation

**Table model:** BIRD's internal table is more like a Loc-RIB. Protocols connect to tables via channels (import/export). Filters on these channels correspond to inbound and outbound policy.

**Lesson for OpenRouter:** BIRD's channel/filter model is a clean abstraction for the RIB pipeline. The equivalent in Rust is: each peer sends into an "import channel" (applying inbound policy), the RIB table computes best paths, and export to each peer goes through an "export channel" (applying outbound policy). Each channel is a typed Rust function, not a configuration object.

### GoBGP

**Process model:** Library-first design. GoBGP's core is a Go package (`pkg/server`) that can be embedded into applications. The daemon is just a thin wrapper. API-first: gRPC is the primary management interface, not CLI.

**Internal structure:**
- `pkg/server` — BGP server lifecycle, peer management
- `pkg/packet/bgp` — wire encode/decode
- Internal RIB with import/export policy hooks
- Policy engine: import policy runs before best-path calculation; export policy runs before UPDATE generation

**Lesson for OpenRouter:** GoBGP's library-first design is worth emulating. Structuring the BGP implementation as a Rust library crate (`openrouter-bgp`) with the binary being a thin driver enables independent testing of protocol logic. The gRPC-first management interface is an alternative to NETCONF — for a learning project, NETCONF/YANG is more instructive, but the API-first principle is sound.

### RustyBGP

**Process model:** Single Rust binary, Tokio async, designed explicitly for multicore exploitation.

**Module structure:**
```
daemon/     — main BGP daemon (rustybgpd)
api/        — gRPC API compatible with GoBGP interface
packet/     — BGP packet parsing and construction
table/      — routing table and path storage
config/     — TOML/YAML configuration
```

**Lesson for OpenRouter:** RustyBGP demonstrates that a clean Rust BGP implementation can have a very flat module structure. The `packet/` and `table/` separation maps directly to the `bgp/` and `rib/` split recommended below. RustyBGP's decision to be gRPC-compatible with GoBGP is a pragmatic interop choice; OpenRouter should target NETCONF/YANG instead for learning value.

---

## System Architecture

### Plane Separation

```
┌──────────────────────────────────────────────────────────────┐
│                      MANAGEMENT PLANE                        │
│  ┌────────────────────────────────────────────────────────┐  │
│  │   NETCONF/YANG Server  (config + operational state)    │  │
│  │   SSH transport  •  get-config / edit-config / get     │  │
│  └────────────────────────────────────────────────────────┘  │
│                             │                                 │
│                    Config Store (Arc<RwLock<Config>>)         │
│                             │ config read / change command    │
├─────────────────────────────┼────────────────────────────────┤
│                       CONTROL PLANE                          │
│                             │                                 │
│  ┌──────────────────┐       │       ┌─────────────────────┐  │
│  │  Peer Manager    │◄──────┘       │   RIB Manager       │  │
│  │                  │               │   (actor task)      │  │
│  │  spawn/track     │               │                     │  │
│  │  peer tasks      │               │  Adj-RIB-In[n]      │  │
│  └───────┬──────────┘               │  Loc-RIB            │  │
│          │ spawn per peer           │  Adj-RIB-Out[n]     │  │
│          ▼                          └─────────┬───────────┘  │
│  ┌──────────────────┐    PeerEvent            │               │
│  │  Peer Task       │───────────────────────► │               │
│  │  (actor task)    │◄────────────────────────│               │
│  │                  │    SendUpdate command    │               │
│  │  BGP FSM         │                         │               │
│  │  TCP I/O         │               ┌─────────▼───────────┐  │
│  │  Timers          │               │   Policy Engine     │  │
│  └──────────────────┘               │   Decision Process  │  │
│   (one per peer)                    └─────────┬───────────┘  │
│                                               │               │
├───────────────────────────────────────────────┼──────────────┤
│                     FIB SYNC LAYER            │               │
│  ┌────────────────────────────────────────────▼───────────┐  │
│  │  FIB Sync Task  (rtnetlink crate)                      │  │
│  │  RTM_NEWROUTE / RTM_DELROUTE → Linux kernel            │  │
│  └────────────────────────────────────────────────────────┘  │
├──────────────────────────────────────────────────────────────┤
│                       DATA PLANE                             │
│  ┌──────────────────────────────────────────────────────┐    │
│  │  Linux kernel IP forwarding  (FIB lookup + routing)  │    │
│  └──────────────────────────────────────────────────────┘    │
└──────────────────────────────────────────────────────────────┘
```

**Key principle:** The data plane is the Linux kernel. OpenRouter does not forward packets itself. It manages the kernel's FIB via Netlink. This is exactly how FRR works.

### Component Boundaries

| Component | Responsibility | Communicates With |
|-----------|---------------|-------------------|
| Peer Task | TCP session, BGP FSM, message encode/decode, hold timer, keepalive timer | RIB Manager via PeerEvent channel; receives SendUpdate from RIB |
| RIB Manager | Owns all route state: Adj-RIB-In, Loc-RIB, Adj-RIB-Out; runs decision process; invokes policy; triggers FIB sync | Receives from all Peer Tasks; sends to Peer Tasks; sends to FIB Sync |
| Policy Engine | Pure transform functions: inbound filter (Adj-In → Loc-RIB), outbound filter (Loc-RIB → Adj-Out) | Called by RIB Manager; reads from Config Store |
| Decision Process | RFC 4271 §9.1 path selection over Adj-RIB-In entries for a prefix | Called by RIB Manager; pure function, no side effects |
| FIB Sync Task | Reconciles Loc-RIB best paths with Linux kernel routing table | Receives RouteInstall/RouteDelete from RIB Manager; owns rtnetlink socket |
| NETCONF Server | SSH listener; handles get-config, edit-config, get RPC; validates YANG | Reads Config Store; sends config change commands to Router coordinator |
| Peer Manager | Spawns peer tasks for configured peers; accepts incoming connections; monitors peer health | Owns collection of JoinHandles; restarts tasks on crash |
| Config Store | Authoritative running configuration; peer definitions, policies, router identity | Read by all components; written only via NETCONF or CLI |

---

## Recommended Crate Structure

Single binary crate for v1. Extract library crates only when protocol logic is stable and reusable boundaries are clear.

```
openrouter/
├── Cargo.toml
├── src/
│   ├── main.rs                  # Init: load config, build runtime, spawn tasks
│   ├── router.rs                # Top-level coordinator: wires subsystems together
│   │
│   ├── bgp/                     # BGP wire protocol — pure encode/decode + FSM
│   │   ├── mod.rs
│   │   ├── messages.rs          # OPEN, UPDATE, KEEPALIVE, NOTIFICATION types
│   │   ├── attributes.rs        # AS_PATH, NEXT_HOP, LOCAL_PREF, MED, COMMUNITIES, etc.
│   │   ├── capabilities.rs      # BGP capability negotiation (RFC 5492)
│   │   ├── fsm.rs               # 6-state FSM: Idle→Connect→Active→OpenSent→OpenConfirm→Established
│   │   ├── session.rs           # Tokio task: owns TCP socket, drives FSM, manages timers
│   │   └── timer.rs             # HoldTimer, KeepaliveTimer, ConnectRetryTimer as Tokio futures
│   │
│   ├── rib/                     # Routing Information Base — RFC 4271 §3.2
│   │   ├── mod.rs
│   │   ├── path.rs              # Route type: Prefix + PathAttributes + metadata
│   │   ├── adj_rib_in.rs        # Per-peer received routes (raw, pre-policy)
│   │   ├── loc_rib.rs           # Best-path selected routes (post-decision)
│   │   ├── adj_rib_out.rs       # Per-peer routes to advertise (post-outbound-policy)
│   │   ├── table.rs             # Prefix-keyed storage: HashMap<Prefix, Vec<Route>>
│   │   └── manager.rs           # RIB actor task: owns all three tables, drives pipeline
│   │
│   ├── decision/                # BGP path selection — RFC 4271 §9.1
│   │   ├── mod.rs               # Entry point: select_best(candidates: &[Route]) -> Option<&Route>
│   │   └── comparators.rs       # Each step as a separate compare function; composable
│   │
│   ├── policy/                  # Route filtering and manipulation
│   │   ├── mod.rs               # apply_inbound / apply_outbound: (Route, Config) -> Option<Route>
│   │   ├── prefix_list.rs       # Prefix range matching
│   │   ├── route_map.rs         # Ordered match/set clause evaluation
│   │   └── community.rs         # Community list matching and manipulation
│   │
│   ├── fib/                     # Kernel forwarding table sync
│   │   ├── mod.rs
│   │   ├── netlink.rs           # rtnetlink: RTM_NEWROUTE, RTM_DELROUTE async wrappers
│   │   └── sync.rs              # FIB sync actor: receives route events, reconciles kernel state
│   │
│   ├── netconf/                 # Management plane — NETCONF/YANG
│   │   ├── mod.rs
│   │   ├── server.rs            # SSH listener + session management
│   │   ├── rpc.rs               # get-config, edit-config, get handlers
│   │   └── yang.rs              # YANG model bindings; validate config against schema
│   │
│   ├── config/                  # Configuration types and loading
│   │   ├── mod.rs
│   │   ├── types.rs             # RouterConfig, PeerConfig, PolicyConfig (serde-deserializable)
│   │   └── loader.rs            # TOML/YAML → config types; validation
│   │
│   └── peer_manager.rs          # Spawn/restart peer tasks; handle incoming TCP connections
│
└── tests/
    ├── bgp_parser_tests.rs      # Unit: parse known-good/bad BGP byte sequences
    ├── fsm_tests.rs             # Unit: FSM state transitions without TCP
    ├── decision_tests.rs        # Unit: path selection with constructed route sets
    ├── policy_tests.rs          # Unit: filter/transform route attributes
    ├── rib_pipeline_tests.rs    # Integration: UPDATE in → Loc-RIB out, no TCP
    └── interop/                 # Integration: Containerlab topology tests
        └── frr_peer_test.rs
```

### Module Design Rationale

- **`bgp/`** knows nothing about RIB. It only knows about wire encoding and FSM state. This means the parser can be tested with raw bytes, no network needed.
- **`rib/`** knows nothing about TCP. The RIB manager receives typed `PeerEvent` messages. This means the RIB pipeline can be tested by injecting events directly.
- **`decision/`** is a set of pure functions over route data. No state, no I/O. Every decision step is independently unit-testable.
- **`policy/`** is also pure functions. `apply_inbound(route, config) -> Option<Route>`. Property-based testing works well here.
- **`fib/`** hides the Netlink dependency behind a trait, enabling a `MockFib` in tests.
- **`netconf/`** is the only component that needs an SSH library. Isolated here so SSH complexity cannot bleed into protocol logic.

---

## Core Architectural Patterns

### Pattern 1: Actor Per Peer (Tokio Task + mpsc Channel)

**What it is:** Each BGP peer runs as an independent Tokio task that owns the TCP socket, drives the FSM, and communicates with the RIB manager exclusively via typed channels.

**Why this matters:** A peer crash (panic), stall, or hold-timer expiry must not affect other peers. Channel isolation guarantees this — the RIB manager detects the channel close (when the peer task drops its sender) as a `SessionDown` event.

**Modeled from:** FRR's I/O thread per peer + main BGP thread. GoBGP's goroutine-per-peer model.

```rust
// Messages a peer sends to the RIB manager
enum PeerEvent {
    RouteReceived {
        peer_id: PeerId,
        nlri: Vec<Prefix>,
        attrs: PathAttributes,
    },
    RouteWithdrawn {
        peer_id: PeerId,
        nlri: Vec<Prefix>,
    },
    SessionEstablished {
        peer_id: PeerId,
        open_msg: OpenMessage,
    },
    SessionDown {
        peer_id: PeerId,
        reason: SessionDownReason,
    },
}

// Commands the RIB manager sends to a peer
enum RouterCommand {
    SendUpdate {
        nlri: Vec<Prefix>,
        attrs: PathAttributes,
    },
    SendWithdraw {
        nlri: Vec<Prefix>,
    },
    SoftReset,
    HardReset,
}

// Spawned once per configured peer
async fn peer_task(
    config: PeerConfig,
    rib_tx: mpsc::Sender<PeerEvent>,
    mut cmd_rx: mpsc::Receiver<RouterCommand>,
) {
    let mut fsm = Fsm::new(&config);
    loop {
        tokio::select! {
            event = fsm.next_event() => {
                let actions = fsm.handle(event);
                for action in actions {
                    process_action(action, &rib_tx, &config).await;
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(RouterCommand::SoftReset) => fsm.soft_reset(),
                    None => break, // channel closed = shutdown
                    _ => {}
                }
            }
        }
    }
}
```

### Pattern 2: RIB as an Actor Task

**What it is:** The RIB is not a shared data structure behind a Mutex. It is a dedicated Tokio task that owns all RIB state. All other components communicate with it via channels.

**Why this matters:** Avoids lock contention when multiple peer tasks receive updates concurrently. Provides a single serialization point for route state changes. Simplifies reasoning about RIB consistency.

**Modeled from:** FRR Zebra's role as the central RIB broker.

```rust
async fn rib_manager_task(
    mut peer_rx: mpsc::Receiver<PeerEvent>,
    fib_tx: mpsc::Sender<FibEvent>,
    peer_handles: Arc<PeerHandles>,  // map from PeerId to cmd sender
    config: Arc<RwLock<RouterConfig>>,
) {
    let mut rib = Rib::new();
    while let Some(event) = peer_rx.recv().await {
        match event {
            PeerEvent::RouteReceived { peer_id, nlri, attrs } => {
                let cfg = config.read().await;
                // 1. Store raw in Adj-RIB-In
                rib.adj_in[peer_id].insert(&nlri, attrs.clone());
                // 2. Apply inbound policy
                if let Some(filtered_attrs) = apply_inbound_policy(peer_id, &attrs, &cfg) {
                    // 3. Run decision process
                    if rib.loc_rib.consider(nlri, peer_id, filtered_attrs) {
                        // 4. Loc-RIB changed: sync FIB and regenerate Adj-Out
                        fib_tx.send(FibEvent::RouteChanged(nlri, rib.loc_rib.best(nlri))).await.ok();
                        rebuild_adj_out_and_send(&mut rib, &nlri, &peer_handles, &cfg).await;
                    }
                }
            }
            PeerEvent::SessionDown { peer_id, .. } => {
                // Withdraw all routes received from this peer
                let affected_prefixes = rib.adj_in[peer_id].drain_all();
                for prefix in affected_prefixes {
                    // re-run decision; may find alternate best path
                    rib.loc_rib.recompute(prefix, &rib.adj_in);
                }
            }
            // ...
        }
    }
}
```

### Pattern 3: Three-Table RIB Pipeline (RFC 4271 §3.2)

**What it is:** Routes flow through exactly three tables: Adj-RIB-In (raw received) → inbound policy + decision process → Loc-RIB (best paths) → outbound policy → Adj-RIB-Out (what to advertise). Never short-circuit this pipeline.

**Why this matters:** Storing raw received routes in Adj-RIB-In enables soft-reset (re-applying policy without tearing down TCP sessions). Storing outbound routes in Adj-RIB-Out makes UPDATE generation deterministic and auditable.

**Modeled from:** Exactly as specified in RFC 4271 §3.2. Both FRR and BIRD implement this model. The RFC explicitly notes that implementations need not keep three physical copies — but the logical separation must be preserved.

```rust
struct Rib {
    // Per-peer: raw routes as received (before inbound policy)
    adj_in: HashMap<PeerId, AdjRibIn>,
    // Best path for each prefix (after decision process)
    loc_rib: LocRib,
    // Per-peer: routes to advertise (after outbound policy)
    adj_out: HashMap<PeerId, AdjRibOut>,
}

struct LocRib {
    // prefix -> (best_peer_id, best_attrs)
    table: HashMap<Prefix, BestPath>,
}

impl LocRib {
    /// Returns true if the best path for this prefix changed.
    fn consider(&mut self, prefix: Prefix, peer_id: PeerId, attrs: PathAttributes) -> bool {
        let candidates = self.gather_candidates(prefix);
        let new_best = select_best_path(&candidates);
        if new_best != self.table.get(&prefix) {
            self.table.insert(prefix, new_best);
            true
        } else {
            false
        }
    }
}
```

### Pattern 4: Event-Driven FSM (RFC 4271 §8)

**What it is:** The BGP FSM transitions between 6 states (Idle, Connect, Active, OpenSent, OpenConfirm, Established) in response to discrete events. No polling. Events include TCP connect/disconnect, received BGP messages, and timer expiries.

**Why this matters:** The RFC defines BGP behavior in terms of exactly these events and transitions. An FSM that matches the RFC structure can be validated against it line by line. This is the single most important architectural decision for protocol correctness.

**FSM states and key transitions (RFC 4271 §8.2.2):**

```
Idle ──[AutomaticStart]──► Connect
Connect ──[TcpConnectionConfirmed]──► OpenSent  (send OPEN)
Connect ──[TcpConnectionFails]──► Active
Active ──[TcpConnectionConfirmed]──► OpenSent   (send OPEN)
OpenSent ──[BGPOpen]──► OpenConfirm              (send KEEPALIVE)
OpenConfirm ──[KeepAliveMsg]──► Established
Established ──[UpdateMsg]──► Established         (process UPDATE)
Established ──[HoldTimer_Expires]──► Idle        (send NOTIFICATION)
Any ──[ManualStop]──► Idle                       (send NOTIFICATION if connected)
```

```rust
#[derive(Debug, Clone, PartialEq)]
enum State { Idle, Connect, Active, OpenSent, OpenConfirm, Established }

#[derive(Debug)]
enum Event {
    AutomaticStart,
    ManualStop,
    TcpConnectionEstablished,
    TcpConnectionFails,
    BgpOpen(OpenMessage),
    BgpKeepalive,
    BgpUpdate(UpdateMessage),
    BgpNotification(NotificationMessage),
    HoldTimerExpired,
    KeepaliveTimerExpired,
    ConnectRetryTimerExpired,
}

// FSM returns actions rather than performing them (pure transition function)
#[derive(Debug)]
enum Action {
    SendOpen(OpenMessage),
    SendKeepalive,
    SendNotification(NotificationMessage),
    SendUpdate(UpdateMessage),
    InitiateTcpConnection(SocketAddr),
    StartHoldTimer(Duration),
    ResetHoldTimer,
    StartKeepaliveTimer(Duration),
    CancelTimers,
    ReportSessionEstablished,
    ReportSessionDown(SessionDownReason),
}

impl Fsm {
    fn handle(&mut self, event: Event) -> Vec<Action> {
        use State::*;
        use Event::*;
        match (&self.state, event) {
            (Idle, AutomaticStart) => {
                self.state = Connect;
                vec![Action::InitiateTcpConnection(self.peer_addr)]
            }
            (OpenSent, BgpOpen(msg)) => {
                // Validate OPEN: check AS number, hold time, BGP ID
                if let Err(e) = self.validate_open(&msg) {
                    self.state = Idle;
                    return vec![Action::SendNotification(e.into()), Action::CancelTimers];
                }
                self.negotiated_hold_time = std::cmp::min(self.hold_time, msg.hold_time);
                self.state = OpenConfirm;
                vec![
                    Action::SendKeepalive,
                    Action::StartHoldTimer(self.negotiated_hold_time),
                    Action::StartKeepaliveTimer(self.negotiated_hold_time / 3),
                ]
            }
            (OpenConfirm, BgpKeepalive) => {
                self.state = Established;
                vec![Action::ResetHoldTimer, Action::ReportSessionEstablished]
            }
            (Established, HoldTimerExpired) => {
                self.state = Idle;
                vec![
                    Action::SendNotification(Notification::hold_timer_expired()),
                    Action::CancelTimers,
                    Action::ReportSessionDown(SessionDownReason::HoldTimerExpired),
                ]
            }
            _ => vec![], // unhandled events are ignored per RFC
        }
    }
}
```

### Pattern 5: Policy as Pure Transform Functions

**What it is:** Policy (prefix-lists, route-maps) is a pure function: `(Route, &PolicyConfig) -> Option<Route>`. `None` means reject. `Some(r)` means accept, `r` may have modified attributes (e.g., LOCAL_PREF set by route-map).

**Why this matters:** Pure functions are trivially unit-tested without any BGP session state. Composable via iterator chains. No hidden state mutations.

```rust
/// Apply inbound policy. Returns None to reject, Some(modified_route) to accept.
fn apply_inbound_policy(
    peer_id: PeerId,
    route: &Route,
    config: &RouterConfig,
) -> Option<Route> {
    let peer_cfg = config.peer(peer_id)?;
    let policy = peer_cfg.inbound_policy.as_ref()?;

    // Prefix-list check
    if let Some(pl) = &policy.prefix_list {
        if !prefix_list_match(pl, route.prefix) {
            return None;
        }
    }

    // Route-map evaluation (ordered match/set clauses)
    let mut modified = route.clone();
    for clause in &policy.route_map.clauses {
        if clause.matches(&modified) {
            clause.apply(&mut modified);
            return match clause.action {
                RouteMapAction::Permit => Some(modified),
                RouteMapAction::Deny => None,
            };
        }
    }
    Some(modified) // implicit permit if no clause matches
}
```

### Pattern 6: FIB Sync as a Reconcile Actor

**What it is:** A dedicated task owns the Netlink socket and maintains a "last-pushed" snapshot of the kernel FIB. When the RIB manager notifies it of a best-path change, it computes the diff and issues only the necessary RTM_NEWROUTE/RTM_DELROUTE calls.

**Why this matters:** Prevents duplicate route additions (Netlink returns errors for duplicates). Makes FIB sync idempotent and recoverable after kernel hiccups.

```rust
async fn fib_sync_task(
    mut rx: mpsc::Receiver<FibEvent>,
    netlink: rtnetlink::Handle,
) {
    let mut pushed: HashMap<Prefix, NextHop> = HashMap::new();

    while let Some(event) = rx.recv().await {
        match event {
            FibEvent::BestPathChanged { prefix, next_hop: Some(nh) } => {
                if pushed.get(&prefix) != Some(&nh) {
                    if pushed.contains_key(&prefix) {
                        netlink.route().del(prefix.into()).execute().await.ok();
                    }
                    netlink.route().add()
                        .destination_prefix(prefix.addr(), prefix.len())
                        .gateway(nh.addr)
                        .execute().await.ok();
                    pushed.insert(prefix, nh);
                }
            }
            FibEvent::BestPathChanged { prefix, next_hop: None } => {
                // No path remains — remove from kernel
                if pushed.remove(&prefix).is_some() {
                    netlink.route().del(prefix.into()).execute().await.ok();
                }
            }
        }
    }
}
```

---

## Data Flow

### Inbound UPDATE (route received from peer)

```
[TCP socket bytes]
  → bgp::messages::parse_update() → UpdateMessage
  → fsm::handle(BgpUpdate) → [Established, record, reset hold timer]
  → PeerEvent::RouteReceived { peer_id, nlri, attrs }
  → rib_manager_task (channel recv)
    → adj_in[peer_id].insert(nlri, attrs)           // store raw
    → policy::apply_inbound(peer_id, attrs, cfg)    // filter/modify
    → loc_rib.consider(nlri, peer_id, filtered)     // decision process
    → if best path changed:
        → FibEvent::BestPathChanged → fib_sync_task
          → rtnetlink RTM_NEWROUTE → Linux kernel FIB
        → for each other peer:
            → adj_out[peer_id].rebuild(loc_rib, outbound_policy)
            → RouterCommand::SendUpdate → peer_task
              → bgp::messages::encode_update() → bytes → TCP
```

### Session Down (peer crashed or hold timer expired)

```
[Hold timer expires OR TCP EOF]
  → fsm transitions to Idle
  → PeerEvent::SessionDown { peer_id }
  → rib_manager_task
    → for each prefix in adj_in[peer_id]:
        → loc_rib.recompute(prefix)       // find next-best or remove
        → if changed: propagate to FIB + other peers
    → adj_in[peer_id].clear()
  → peer_manager: restart peer task after ConnectRetry timer
```

### Configuration Change via NETCONF

```
[NETCONF edit-config RPC (SSH)]
  → netconf::rpc::handle_edit_config()
  → yang::validate(new_config)
  → config_store.write(new_config)
  → router_coordinator.send(ConfigChange::PolicyUpdated(peer_id))
    → rib_manager: re-apply inbound/outbound policy for affected peers
      → soft-reset: replay adj_in routes through new policy → rebuild loc_rib
```

---

## Testing Strategy per Component

### Unit-Testable Without Tokio Runtime

These components are pure functions or pure state. Test with `#[test]`, no async:

| Component | What to Test | Approach |
|-----------|-------------|----------|
| `bgp/messages.rs` | Parse known-good BGP bytes (captured from Wireshark/tcpdump) | Assert field values from fixed byte arrays |
| `bgp/messages.rs` | Parse known-bad BGP bytes → correct error | Feed RFC-mandated error cases |
| `bgp/attributes.rs` | AS_PATH serialization round-trip | Encode then decode, assert equal |
| `bgp/fsm.rs` | All 6×N state transitions from RFC §8.2.2 | Construct FSM, call `handle(event)`, assert new state + actions |
| `decision/` | Path selection tie-breaking order | Construct `Vec<Route>` with controlled attributes, assert winner |
| `policy/` | Prefix-list match/deny, route-map set LOCAL_PREF | Feed routes, assert accept/reject and attribute mutations |
| `rib/loc_rib.rs` | Best path changes when better path arrives | Insert routes, verify `consider()` return value and table state |

### Integration-Testable Without Network (tokio::test)

These components need a Tokio runtime but not real TCP/netlink:

| Component | What to Test | Approach |
|-----------|-------------|----------|
| `rib/manager.rs` | UPDATE in → Loc-RIB updated correctly | Inject `PeerEvent` into channel, read FibEvent output |
| `rib/manager.rs` | SessionDown withdraws routes from Loc-RIB | Inject SessionDown after RouteReceived, verify Loc-RIB empty |
| Full RIB pipeline | Multi-peer eBGP path selection | Simulate 3 peers sending competing routes via channels |
| Route reflector | ORIGINATOR_ID + CLUSTER_LIST set correctly | Verify UPDATE attributes on outgoing messages |

**Mock pattern for FIB:**
```rust
#[cfg(test)]
struct MockFib {
    routes: Arc<Mutex<HashMap<Prefix, NextHop>>>,
}

#[async_trait]
impl FibInterface for MockFib {
    async fn add_route(&self, prefix: Prefix, nh: NextHop) {
        self.routes.lock().await.insert(prefix, nh);
    }
    async fn del_route(&self, prefix: Prefix) {
        self.routes.lock().await.remove(&prefix);
    }
}
```

### End-to-End Tests (Containerlab)

Test against real BGP implementations:

| Test | Setup | Assertion |
|------|-------|-----------|
| eBGP session establishment with FRR | Containerlab: openrouter + frr container, veth | Session reaches Established; FRR shows peer state Up |
| Route exchange eBGP | FRR advertises 192.0.2.0/24 | OpenRouter Loc-RIB contains 192.0.2.0/24 with FRR as next-hop |
| FIB installation | As above | `ip route show` on openrouter shows 192.0.2.0/24 via FRR |
| iBGP with route reflector | 3 routers: RR (openrouter) + 2 clients (FRR) | Client 1 routes visible in Client 2 with ORIGINATOR_ID set |
| Hold timer expiry | Kill FRR keepalive | OpenRouter withdraws routes, session resets |
| Policy filter | Configure prefix-list denying 192.0.2.0/24 | Route not installed in Loc-RIB despite peer advertising it |

---

## Anti-Patterns

### Anti-Pattern 1: Shared Mutable RIB Behind a Global Mutex

**What:** `Arc<Mutex<Rib>>` shared across all peer tasks.

**Why wrong:** Every peer acquiring the same lock serializes UPDATE processing. Under heavy churn (receiving full BGP table from multiple peers simultaneously), this causes contention and potential deadlock if any task holds the lock while waiting on a channel.

**Instead:** RIB as an actor task. Peer tasks send typed events into a channel. The RIB task is the only writer of RIB state. No lock needed.

### Anti-Pattern 2: FSM State Coupled to Network I/O

**What:** The FSM directly calls `socket.read()` and `socket.write()` inside state transition code.

**Why wrong:** Cannot unit-test the FSM without a real TCP connection. Cannot simulate error conditions (TCP drops, malformed messages) without network mocking.

**Instead:** FSM returns `Vec<Action>`. The session task executes actions (writes to socket). The FSM receives events from the session task (reads from socket). FSM is pure state logic.

### Anti-Pattern 3: Skipping Adj-RIB-In (Storing Only Post-Policy Routes)

**What:** Apply inbound policy during parse and store only the filtered result.

**Why wrong:** Soft-reset (`clear ip bgp soft in`) requires replaying received routes through new policy without tearing down the TCP session. Without raw Adj-RIB-In, this is impossible — you must hard-reset (drop TCP session, lose all routes during reconvergence).

**Instead:** Always store raw received routes in Adj-RIB-In. Apply policy when running the decision process. Soft-reset = re-run decision process over existing Adj-RIB-In with new policy.

### Anti-Pattern 4: Blocking Syscalls in Async Tasks

**What:** Using blocking Netlink socket calls inside a `tokio::spawn` task.

**Why wrong:** Blocks a Tokio worker thread. If the FIB sync task blocks for 100ms on a kernel call, other tasks (keepalive timers) miss their deadlines, causing spurious hold-timer expiry and peer drops.

**Instead:** Use the `rtnetlink` crate (async Netlink). For any unavoidably blocking operation, use `tokio::task::spawn_blocking`.

### Anti-Pattern 5: Sleep-Based Hold Timer

**What:** `std::thread::sleep(hold_time)` per peer in a separate OS thread.

**Why wrong:** OS thread-per-peer wastes resources (each thread has a ~8MB stack by default). `sleep()` is inaccurate. Hard to cancel cleanly on reset.

**Instead:** `tokio::time::timeout` or `tokio::time::sleep` within the peer async task, combined with `tokio::select!`. Cancellation is natural — drop the future.

```rust
// Hold timer with tokio::select!
loop {
    tokio::select! {
        msg = socket.recv_bgp_message() => {
            // Receiving any message resets the hold timer
            // (in practice: reset hold_timer_deadline)
            process_message(msg, &mut fsm).await;
        }
        _ = tokio::time::sleep_until(hold_timer_deadline) => {
            // Hold timer expired
            fsm.handle(Event::HoldTimerExpired);
            break;
        }
        _ = keepalive_interval.tick() => {
            send_keepalive(&mut socket).await;
        }
    }
}
```

### Anti-Pattern 6: NETCONF Server Calling BGP Internals Directly

**What:** NETCONF RPC handler directly modifies peer FSM state or RIB tables.

**Why wrong:** Creates tight coupling between management plane and control plane. Race conditions if NETCONF modifies a peer while the peer task is mid-transition.

**Instead:** NETCONF writes to Config Store, then sends a command to the Router coordinator via channel. The coordinator decides how to apply the change (e.g., send `SoftReset` command to affected peer task). NETCONF never touches BGP session state directly.

---

## How FRR/BIRD/GoBGP Lessons Map to This Design

| Decision | FRR | BIRD | GoBGP | OpenRouter |
|----------|-----|------|-------|------------|
| Process model | Multi-process (one daemon per protocol) | Single process | Single process (library-embeddable) | Single process |
| Concurrency | pthreads + event loop per thread | Cooperative multithreading (BIRD 3) | Goroutines | Tokio async tasks |
| RIB ownership | Centralized in Zebra | Centralized in protocol tables | Centralized in server.BgpServer | Centralized in rib_manager_task |
| I/O isolation | Dedicated I/O thread in bgpd | Event loop (non-blocking) | Per-peer goroutine | Per-peer tokio task (non-blocking) |
| Policy model | import/export filters (YANG callbacks) | import/export filter language | import/export policy | Pure transform functions |
| Management | YANG northbound (NETCONF, RESTCONF, gRPC) | birdc CLI + BGPd config language | gRPC API (OpenConfig) | NETCONF/YANG |
| FIB injection | Zebra → Netlink | Protocol → Netlink directly | Application-managed | fib_sync_task → rtnetlink |
| Test strategy | CI with unit tests + virtual lab | — | Unit + CI | Unit + Containerlab |

---

## Component Dependency Order (Build Sequence)

Build in this order to always have testable increments:

```
Phase 1: Types only — no I/O, no async
    Prefix, IpAddr/Cidr types
    PathAttributes (AS_PATH, NEXT_HOP, LOCAL_PREF, MED, COMMUNITY)
    BGP message types (OPEN, UPDATE, KEEPALIVE, NOTIFICATION structs)
    BGP wire parser + serializer
    → Testable: parse fixed byte sequences

Phase 2: FSM — no I/O, no async
    6-state FSM with Event → Vec<Action> transition function
    Timer types as abstract deadlines (not real Tokio futures yet)
    → Testable: state transition table from RFC §8.2.2

Phase 3: RIB data structures — no I/O, no async
    Adj-RIB-In, Loc-RIB, Adj-RIB-Out table types
    Decision process (RFC 4271 §9.1 comparators)
    Policy engine (prefix-list, route-map)
    → Testable: inject routes, verify best path selection

Phase 4: Async glue — Tokio tasks + channels
    Peer session task (TCP + FSM + timers)
    RIB manager actor (channel-driven pipeline)
    FIB sync actor (rtnetlink, behind trait for testing)
    Peer manager (spawn/restart peer tasks)
    → Testable: inject PeerEvents directly without TCP

Phase 5: iBGP + Route Reflector
    LOCAL_PREF propagation in iBGP
    next-hop-self
    ORIGINATOR_ID + CLUSTER_LIST for route reflection
    → Testable: multi-peer in-memory simulation

Phase 6: Management plane
    NETCONF SSH server
    YANG model for BGP config and operational state
    Config store + change commands
    → Testable: NETCONF RPC unit tests

Phase 7: End-to-end lab validation
    Containerlab topology: openrouter + FRR peers
    Automated test assertions on route tables + packet forwarding
```

---

## Key External Libraries

| Library | Version | Purpose | Confidence |
|---------|---------|---------|------------|
| tokio | 1.x | Async runtime, task spawning, timers, channels | HIGH — de facto standard |
| bytes | 1.x | Zero-copy byte buffer for BGP message parsing | HIGH |
| rtnetlink | 0.x | Async Netlink for FIB injection (RTM_NEWROUTE etc) | HIGH — rust-netlink org |
| serde / serde_json / toml | 1.x | Configuration deserialization | HIGH |
| thiserror | 1.x | Error types per module | HIGH |
| tracing | 0.x | Structured logging per peer/prefix | HIGH |
| yang2 | 0.x | YANG schema validation (bindings to libyang2) | MEDIUM — limited Rust ecosystem |
| russh | 0.x | SSH server for NETCONF transport | MEDIUM — verify current maintenance |

---

## Sources

- [FRR Process Architecture — event loop, threading model, bgpd 3-thread design](https://docs.frrouting.org/projects/dev-guide/en/latest/process-architecture.html)
- [FRR Northbound Architecture — YANG callbacks, NETCONF/RESTCONF/gRPC plugins](https://docs.frrouting.org/projects/dev-guide/en/latest/northbound/architecture.html)
- [FRRouting RIB and FIB — Ivan Pepelnjak analysis of Zebra's role](https://blog.ipspace.net/2024/03/frr-rib-fib/)
- [BIRD Internet Routing Daemon — architecture, single-process event loop, BIRD 3 multithreading](https://bird.network.cz/)
- [GoBGP — library-first API design, pkg/server structure, import/export policy model](https://github.com/osrg/gobgp)
- [RustyBGP — Rust BGP implementation, module structure](https://github.com/osrg/rustybgp)
- [Actors with Tokio — Alice Ryhl, canonical Rust actor pattern with mpsc channels](https://ryhl.io/blog/actors-with-tokio/)
- [RFC 4271 — BGP-4: Adj-RIB model §3.2, FSM §8, decision process §9.1](https://datatracker.ietf.org/doc/rfc4271/)
- [RFC 4456 — BGP Route Reflection: ORIGINATOR_ID and CLUSTER_LIST](https://datatracker.ietf.org/doc/rfc4456/)
- [rtnetlink crate — async Rust Netlink for kernel FIB management](https://github.com/rust-netlink/rtnetlink)
- [BGP RIB tables — Adj-RIBs-In, Loc-RIB, Adj-RIBs-Out explained](https://cordero.me/understanding-bgp-routing-tables-adj-ribs-in-loc-rib-and-adj-ribs-out/)

---

*Architecture research for: OpenRouter — Rust software BGP router*
*Researched: 2026-03-19*
