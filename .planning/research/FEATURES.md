# Feature Research

**Domain:** CLI, Config Persistence, and BFD — operational tooling and fast failure detection for an existing Rust BGP router
**Researched:** 2026-03-23
**Confidence:** HIGH — CLI patterns verified against FRR vtysh documentation and Cisco/Junos design; BFD behavior verified against RFC 5880, RFC 5881, RFC 5882, RFC 9384, and FRR BFD implementation; config persistence verified against FRR, bgpd-rs, and RustyBGP patterns

---

## Context: v2.2 Scope Only

v2.1 shipped IPv6 Unicast MP-BGP. This file covers ONLY what is new in v2.2.

**Do not re-implement:**

| Feature | Status |
|---------|--------|
| BGP FSM, RIB, policy engine | DONE |
| gRPC management (GetOperationalState, ApplyConfig) | DONE |
| FIB sync via netlink (IPv4 + IPv6) | DONE |
| TCP-MD5 auth, Graceful Restart, MP-BGP | DONE |
| FRR + BIRD interop via Containerlab | DONE |

---

## Feature Landscape

### Table Stakes (Users Expect These)

Features that anyone evaluating this as a real router will assume exist. Missing these makes the project feel like a toy.

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| **Interactive CLI with tab completion** | Every production router (Cisco IOS, Junos, FRR vtysh) provides an interactive shell. No operator wants to write gRPC stubs to check BGP neighbor state | MEDIUM | Industry standard is Cisco-like modal CLI: user mode → privileged exec → config mode. Tab completion on partial commands. `?` for help. History. `reedline` in Rust is the nushell line editor and handles all of this with a custom `Completer` trait |
| **`show bgp summary` command** | First command any network engineer types after establishing a BGP session. Shows neighbor state, uptime, and prefix counts at a glance | LOW | Delegates to existing gRPC `GetOperationalState`. Output format mirrors FRR/Cisco: columns for neighbor address, AS, MsgRcvd, MsgSent, State/PfxRcd |
| **`show bgp neighbors [addr]` command** | Detailed per-neighbor view: FSM state, capabilities negotiated, hold timer, connect-retry, statistics | LOW | Already available in gRPC response; just a formatting task |
| **`show ip route` / `show bgp rib`** | Operators need to inspect the routing table to verify learned routes | MEDIUM | Must expose both IPv4 and IPv6 RIBs. Format: destination/prefix, next-hop, AS path, local-pref |
| **`show running-config`** | Shows the full configuration currently active in the router. Standard on every platform | LOW | Serialize current in-memory config to a human-readable format (TOML is natural for Rust; Cisco uses its own DSL) |
| **Config persistence: save and load** | Router configuration must survive restart. Users expect `write` or `save` to persist and config to reload on startup | MEDIUM | Two files: `startup.toml` (on disk, loaded at boot) and running config (in memory, modified at runtime). FRR uses `/etc/frr/frr.conf`; write with `write file` |
| **`configure terminal` / config mode** | Making config changes via CLI is expected. No operator wants to call gRPC directly for routine changes | HIGH | Modal CLI transition. Commands under `router bgp`, `neighbor`, `bfd` nodes. Changes go to running config. Must `write`/`save` to make them persistent |
| **BFD session management** | Any router running BGP in a production-like topology needs sub-second failure detection. BGP hold timer default is 90s; BFD can detect failures in 300ms or less | HIGH | RFC 5880 single-hop asynchronous mode. UDP port 3784. Sessions created per-peer. Three-way handshake (AdminDown → Down → Init → Up) |
| **BGP-BFD integration: fast session teardown** | When BFD detects a link failure, BGP must tear down the session immediately rather than waiting for hold timer expiry (up to 90 seconds) | MEDIUM | RFC 5882: BFD Down event triggers BGP NOTIFICATION Cease (code 6) with subcode "BFD Down" (RFC 9384 subcode 10). Reduces convergence from 90s to <1s |
| **`show bfd peers` command** | Operator needs to see BFD session state, timers, and packet counters alongside BGP state | LOW | Shows discriminator, state (AdminDown/Down/Init/Up), TX/RX intervals, detect multiplier, diagnostic code |

### Differentiators (Operationally Valuable, Not Required for MVP)

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| **Config diff: running vs startup** | Engineers need to know what has changed since the last save. Cisco: `show running-config` vs `show startup-config`. FRR: side-by-side diff | MEDIUM | Compare in-memory running config serialization against on-disk startup file. A simple line diff is sufficient; a structured diff is better |
| **`no shutdown` / `shutdown` per neighbor** | Administratively bring a BGP session up or down via CLI without removing config | LOW | Sets `admin_down` flag on peer. BGP sends NOTIFICATION Cease. BFD session also torn down |
| **BFD strict mode (draft-ietf-idr-bgp-bfd-strict-mode)** | Prevents BGP from reaching Established until BFD is Up. Guarantees that a BGP session only exists when the forwarding path is verified | MEDIUM | BGP FSM must not transition from OpenConfirm to Established until associated BFD session is Up. If BFD stays Down, HoldTimer expires and BGP closes normally. FRR supports: `neighbor X bfd strict`. This is an IETF draft (revision 16 as of early 2026), not yet an RFC |
| **BFD per-peer timer profiles** | Lets operators tune detection intervals per peer class (eBGP vs iBGP vs critical peers) without repeating config | LOW | Named profile objects with `desired-min-tx`, `required-min-rx`, and `detect-mult`. Assign to neighbors. FRR calls these "BFD profiles" |
| **`clear bgp neighbor X soft` via CLI** | Trigger Route Refresh without session teardown. Already exists in gRPC; exposing it in CLI makes it accessible | LOW | Delegates to existing gRPC `SoftReconfigIn` |
| **Config reload (SIGHUP or CLI command)** | Re-read startup config and apply diff to running config. bgpd-rs supports this via SIGHUP | MEDIUM | Useful for scripted config updates. Applies delta: new peers added, removed peers torn down, changed timers updated. Requires diff engine on structured config |

### Anti-Features (Do Not Build in v2.2)

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|-----------------|-------------|
| **BFD echo mode** | Echo mode reduces CPU by letting the peer loop packets back through its forwarding plane, enabling faster detection with less overhead | Requires the forwarding plane to loop packets at hardware speed. In a software router without kernel forwarding path integration, echo mode adds complexity for minimal gain. FRR only enables it when the kernel/dataplane supports it | Asynchronous mode only for v2.2. Echo mode is a v3+ optimization when hardware/kernel dataplane integration is added |
| **BFD multihop (RFC 5883, port 4784)** | Some topologies need BFD across multiple hops (e.g., iBGP over multiple hops, loopback-addressed BGP) | Multihop adds TTL handling (TTL Security), different UDP port, and different session identification logic. The learning topology uses single-hop eBGP and iBGP over direct links | Single-hop BFD (RFC 5881) only for v2.2. Multihop can be added when multi-hop BGP topologies are tested |
| **Netconf/YANG CLI** | Some engineers expect YANG-modeled config (like Junos netconf) | Adds XML/YANG parsing, schema validation, and deviation handling. No benefit for a learning project where TOML is already well understood | TOML config files for v2.2. NETCONF/YANG was listed in PROJECT.md as future scope |
| **BGP BFD strict-mode as a v2.2 requirement** | Strict-mode is a natural extension once basic BFD works | draft-ietf-idr-bgp-bfd-strict-mode is still an IETF draft (not RFC). FRR 8.x had bugs with it (issue #16186). Adds FSM complexity before basic BFD integration is stable | Implement basic BFD (session down → BGP teardown). Strict mode in a follow-up once non-strict integration is tested and stable |
| **Full transactional config (commit/rollback)** | Junos and some modern NOS platforms support atomic config transactions with rollback | Requires a complete candidate configuration model, diff engine, and rollback history. Enormous scope for a v2.2 milestone | Simple running/startup model: changes take effect immediately on running config; `write` persists. Rollback means reloading startup config |
| **SSH CLI access** | Production routers are accessed over SSH, not local console | Adds SSH server implementation complexity. The learning project is run locally or in Containerlab where local access is fine | Local binary access for v2.2. SSH binding could use `russh` crate in a future milestone if needed |
| **`show interface` / interface configuration** | Complete NOS feature set includes interface management | Interface management is kernel territory; OpenRouter delegates to the host OS. FIB sync manages routes, not interfaces directly | Document that interface config happens at the OS level (ip addr, ip link). Out of scope |

---

## Feature Dependencies

```
[Config Persistence: TOML load on startup]
    └──required-by──> [Interactive CLI: show running-config]
    └──required-by──> [Interactive CLI: write / save command]
    └──required-by──> [Config diff: running vs startup]

[Interactive CLI (reedline + modal modes)]
    └──requires──> [command dispatch to gRPC / in-process APIs]
    └──enables──> [show bgp summary]
    └──enables──> [show bgp neighbors]
    └──enables──> [show ip route]
    └──enables──> [show running-config]
    └──enables──> [configure terminal → config mode]
    └──enables──> [show bfd peers]  (once BFD exists)

[BFD Session Manager (RFC 5880 state machine)]
    └──requires──> [UDP socket on port 3784]
    └──requires──> [per-peer discriminator assignment]
    └──enables──> [BGP-BFD integration]
    └──enables──> [show bfd peers]

[BGP-BFD Integration (RFC 5882)]
    └──requires──> [BFD Session Manager]
    └──requires──> [existing BGP FSM NOTIFICATION mechanism]
    └──produces──> [NOTIFICATION Cease / BFD Down subcode (RFC 9384)]

[neighbor bfd config option]
    └──requires──> [BFD Session Manager]
    └──requires──> [Config Persistence: TOML schema extension for BFD]
```

### Dependency Notes

- **Config persistence is a prerequisite for everything CLI.** The CLI reads and writes config. Without a persistent config schema, the CLI has no durable state to display or modify.
- **BFD session manager is independent of CLI.** BFD can be wired up directly via config at startup and managed in-process without any CLI commands. CLI commands for BFD are an enhancement on top.
- **BGP-BFD integration requires only the existing NOTIFICATION path.** The FSM already sends NOTIFICATION messages. BGP-BFD integration just needs to call `send_notification(Cease, BfdDown)` when the BFD session for a peer goes Down. No BGP FSM refactor required.
- **BFD strict-mode is explicitly deferred.** It requires BGP FSM to block the OpenConfirm→Established transition, which is a non-trivial FSM change. Basic BFD (session down → teardown) is independent and simpler.

---

## MVP Definition

### Launch With (v2.2)

Minimum viable set — makes OpenRouter operationally usable with interactive inspection, durable config, and fast failure detection.

- [ ] **Config persistence: TOML load on startup** — Load `startup.toml` at process start. Config schema extends existing `PeerConfig` to include BFD fields.
- [ ] **Config persistence: write/save to disk** — CLI command or gRPC call writes running config to `startup.toml`. Changes to running config survive restart.
- [ ] **Interactive CLI binary** — Separate binary or `openrouter-cli` mode that connects to the running router (via gRPC or in-process) and provides a reedline REPL with tab completion, history, and `?` help.
- [ ] **`show bgp summary`** — BGP neighbor state table. Neighbor address, AS, uptime, state, prefixes received.
- [ ] **`show bgp neighbors [addr]`** — Detailed per-neighbor operational state.
- [ ] **`show ip route`** — Loc-RIB contents for IPv4 and IPv6.
- [ ] **`show running-config`** — Current config serialized as TOML.
- [ ] **BFD session manager** — RFC 5880 asynchronous mode. UDP port 3784. AdminDown/Down/Init/Up state machine. Per-peer discriminators. Timer negotiation (desired-min-tx, required-min-rx, detect-mult).
- [ ] **BGP-BFD integration** — When BFD session for a configured peer goes Down, trigger BGP NOTIFICATION Cease with BFD Down subcode (RFC 9384). Session tears down immediately, not after hold timer expiry.
- [ ] **`neighbor X bfd` config option** — Per-peer BFD enable in TOML config and via CLI config mode.
- [ ] **`show bfd peers`** — BFD session state, discriminators, timers, packet counters.
- [ ] **Containerlab BFD validation** — Verify BFD sessions come Up against FRR. Verify BGP tears down within one detection interval when a link is simulated down.

### Add After Validation (v2.2.x)

- [ ] **Config diff: running vs startup** — Show what has changed since last save. Trigger: useful once config changes via CLI are happening in practice.
- [ ] **`configure terminal` config mode** — Full modal CLI for making config changes. Trigger: gRPC-only config is proving awkward in lab sessions.
- [ ] **BFD per-peer timer profiles** — Named profile objects. Trigger: testing different detection intervals for eBGP vs iBGP peers.
- [ ] **`clear bgp neighbor X soft`** — Route Refresh trigger via CLI. Trigger: already exists in gRPC; CLI exposure is low effort once modal config mode is in place.

### Future Consideration (v3+)

- [ ] **BFD echo mode** — Requires kernel forwarding path integration for loopback.
- [ ] **BFD multihop (RFC 5883)** — Requires multi-hop BGP topology to test.
- [ ] **BFD strict-mode (draft-ietf-idr-bgp-bfd-strict-mode)** — IETF draft still in flux; wait for RFC publication and FRR stable support.
- [ ] **SSH CLI access** — Remote access via russh; useful for production-like topology.
- [ ] **NETCONF/YANG** — Already in PROJECT.md as v3+ scope.

---

## Feature Prioritization Matrix

| Feature | Learning Value | Implementation Cost | v2.2 Priority |
|---------|----------------|---------------------|---------------|
| Config persistence (TOML load/save) | HIGH — foundation for all config | LOW | P1 |
| Interactive CLI (reedline, show commands) | HIGH — makes router feel real | MEDIUM | P1 |
| show bgp summary / neighbors / route | HIGH — standard operational tool | LOW | P1 |
| BFD session manager (RFC 5880) | HIGH — new protocol, core of v2.2 | HIGH | P1 |
| BGP-BFD integration (RFC 5882) | HIGH — demonstrates protocol integration | MEDIUM | P1 |
| neighbor bfd config option | HIGH — wires BFD into BGP config | LOW | P1 |
| show bfd peers | MEDIUM — visibility into BFD state | LOW | P1 |
| Containerlab BFD validation | HIGH — proves end-to-end correctness | MEDIUM | P1 |
| Config diff: running vs startup | MEDIUM — operational nicety | MEDIUM | P2 |
| configure terminal / config mode | MEDIUM — removes gRPC dependency | HIGH | P2 |
| BFD timer profiles | MEDIUM — tuning capability | LOW | P2 |
| clear bgp neighbor soft (CLI) | LOW — already exists via gRPC | LOW | P2 |
| BFD echo mode | LOW — learning project has no HW forwarding plane | HIGH | P3 |
| BFD multihop | LOW — no multi-hop topology yet | HIGH | P3 |
| BFD strict-mode | MEDIUM — but IETF draft is unstable | HIGH | P3 |

**Priority key:**
- P1: Must have for v2.2 launch
- P2: Should have, add when P1 stable
- P3: Future consideration

---

## Reference Implementations

How FRR, Cisco, and BIRD approach each area — informs design decisions.

### CLI Design (FRR vtysh)

FRR vtysh provides a Cisco-like modal CLI organized by modes:
- User mode (view only) → `enable` → Privileged exec → `configure terminal` → Config mode
- Config sub-modes: `router bgp [ASN]`, `neighbor X`, `bfd`
- Tab completion and `?` for context-sensitive help
- `write` persists config to `/etc/frr/frr.conf`
- `show running-config` dumps current config
- BFD show commands: `show bfd peers`, `show bfd peer [addr]`, `show bfd peers counters`
- BGP-BFD: `neighbor X bfd`, `neighbor X bfd profile [name]`, `neighbor X bfd strict`

### Config Persistence (bgpd-rs / RustyBGP)

bgpd-rs (Rust BGP implementation) uses TOML for peer config with SIGHUP reload. RustyBGP (GoBGP-derived Rust) uses TOML/YAML matching GoBGP format. Both store structured config in a file and deserialize via serde at startup. No transactional commit model — changes are either applied immediately (running) or loaded from file (startup).

### BFD (RFC 5880 specifics)

- **UDP port:** 3784 for single-hop (RFC 5881), source port 49152–65535
- **State machine:** AdminDown (0) → Down (1) → Init (2) → Up (3)
- **Three-way handshake:** Both peers must see each other's discriminator before transitioning to Up
- **Discriminators:** `My Discriminator` (nonzero, locally assigned) and `Your Discriminator` (reflected from peer; 0 until received). Used for session demultiplexing when multiple BFD sessions exist between the same pair of addresses
- **Timers negotiated:** `Desired Min TX Interval` and `Required Min RX Interval` — agreed interval is the max of the two sides' values. `Detect Mult` × agreed interval = detection time
- **Typical values:** 300ms TX/RX, detect-mult=3 → 900ms detection. 100ms TX/RX, detect-mult=3 → 300ms detection
- **Failure signaling to BGP:** RFC 5882 says BFD Down SHOULD trigger control protocol action. RFC 9384 defines BGP Cease subcode 10 ("BFD Down") for clean session teardown notification

---

## RFC References

| Feature | RFC | Section |
|---------|-----|---------|
| BFD core state machine and packet format | RFC 5880 | §6 |
| BFD single-hop IPv4/IPv6, UDP port 3784 | RFC 5881 | §3–4 |
| BFD generic application to routing protocols | RFC 5882 | §3 |
| BGP Cease NOTIFICATION subcode for BFD Down | RFC 9384 | §3 |
| BGP NOTIFICATION Cease message format | RFC 4271 | §6.7 |
| BFD strict-mode (IETF draft, not yet RFC) | draft-ietf-idr-bgp-bfd-strict-mode-16 | §3–4 |

---

## Sources

- [RFC 5880: Bidirectional Forwarding Detection](https://www.rfc-editor.org/rfc/rfc5880) — state machine, packet format, timer negotiation
- [RFC 5881: BFD for IPv4 and IPv6 Single Hop](https://www.rfc-editor.org/rfc/rfc5881.html) — UDP port 3784, TTL=255, encapsulation
- [RFC 5882: Generic Application of BFD](https://www.rfc-editor.org/rfc/rfc5882) — how BFD Down triggers control protocol action
- [RFC 9384: BGP Cease NOTIFICATION Subcode for BFD](https://datatracker.ietf.org/doc/rfc9384/) — subcode 10 for clean BGP teardown on BFD failure
- [FRR BFD documentation](https://docs.frrouting.org/en/latest/bfd.html) — show commands, configuration model, profile support, BGP integration commands
- [FRR Basic Commands documentation](https://docs.frrouting.org/en/latest/basic.html) — vtysh CLI modes, write file, show running-config
- [FRR CLI developer guide](https://docs.frrouting.org/projects/dev-guide/en/latest/cli.html) — modal CLI design, command grammar
- [reedline on crates.io](https://crates.io/crates/reedline) — nushell line editor for Rust; custom Completer trait; ColumnarMenu for selection
- [reedline-repl-rs on crates.io](https://crates.io/crates/reedline-repl-rs) — higher-level REPL wrapper around reedline
- [bgpd-rs: BGP peering tool in Rust](https://github.com/thepacketgeek/bgpd-rs) — TOML config, SIGHUP reload pattern
- [RustyBGP](https://github.com/osrg/rustybgp) — TOML/YAML config format in a Rust BGP implementation
- [BGP BFD strict-mode IETF draft (revision 16)](https://datatracker.ietf.org/doc/draft-ietf-idr-bgp-bfd-strict-mode/) — strict mode behavior and FSM implications
- [Wikipedia: Bidirectional Forwarding Detection](https://en.wikipedia.org/wiki/Bidirectional_Forwarding_Detection) — overview and mode descriptions
- [Network World: BFD timer behavior](https://www.networkworld.com/article/2222661/bidirectional-forwarding-detection--bfd----a-little-about-timers.html) — timer negotiation mechanics

---

*Feature research for: CLI, Config Persistence, BFD — OpenRouter v2.2 milestone*
*Researched: 2026-03-23*
