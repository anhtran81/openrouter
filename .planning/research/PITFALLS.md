# Pitfalls Research

**Domain:** Adding interactive CLI, configuration persistence, and BFD (RFC 5880) to existing Rust BGP router
**Researched:** 2026-03-23
**Confidence:** HIGH (RFC text verified, codebase inspected directly, FRR issue tracker reviewed, Tokio docs verified)

---

## Critical Pitfalls

### Pitfall 1: Blocking the Tokio Runtime with Readline I/O

**What goes wrong:**
`rustyline` and most readline crates block the calling thread waiting for user input — they call `std::io::stdin().read_line(...)` internally, which is a blocking syscall. If you call this directly from an `async fn` inside the Tokio runtime (without `spawn_blocking`), the worker thread that processes the read blocks. Under Tokio's `#[tokio::main]` with the multi-thread runtime (which this project uses via `tokio = { features = ["full"] }`), this silently starves other tasks running on the same worker thread. The router may stop sending BGP keepalives, fail to process peer events, or stop responding to gRPC management commands — all while appearing to work when the CLI is idle.

**Why it happens:**
The CLI implementation is often the last feature added to an otherwise-async system. The developer writes a tight synchronous REPL loop (read line → dispatch command → print result) without realizing that readline is blocking. The code compiles and works in manual testing because there is no concurrent load on the runtime during manual CLI usage.

**How to avoid:**
Run the readline loop inside `tokio::task::spawn_blocking`. The blocking thread pool is designed for exactly this pattern. Communicate with the rest of the actor system via `mpsc` channels: the CLI task sends `ManagementCommand` variants over the existing management channel and awaits replies via `oneshot`. The CLI thread uses `mpsc::Sender::blocking_send` and `oneshot::Receiver::blocking_recv` — the blocking variants that are correct for use outside async context.

```rust
// Correct pattern: CLI runs in spawn_blocking, communicates via channels
let management_tx_clone = management_tx.clone();
tokio::task::spawn_blocking(move || {
    let mut rl = rustyline::Editor::<()>::new().unwrap();
    loop {
        let line = rl.readline("openrouter# ");
        // parse + dispatch via management_tx_clone.blocking_send(...)
    }
});
```

**Warning signs:**
- BGP sessions drop or flap when the CLI is active
- gRPC `GetOperationalState` calls hang while the CLI is reading input
- `TOKIO_WORKER_THREADS=1` causes the router to freeze completely when readline blocks

**Phase to address:**
CLI scaffolding phase — the first phase of CLI implementation. Must be the foundation before any command dispatch is built.

---

### Pitfall 2: Config Persistence Serializing Runtime-Only Fields (`is_restarting`, Operational State)

**What goes wrong:**
`RouterConfig` already has `#[serde(skip)] pub is_restarting: bool` — a runtime field that must not be persisted. When the startup-config file is written, `toml::to_string(&config)` serializes the full struct. Any field that represents runtime state (not user-authored intent) will be written to disk and then misread on next startup.

The v2.2 addition of BFD will introduce additional runtime state (discriminator values, session up/down status, echo timers). If BFD session state ends up inside `RouterConfig` rather than in a separate `BfdState` struct, it will corrupt the startup config.

A subtler variant: `RouterConfig` currently derives only `Deserialize`, not `Serialize`. Adding `Serialize` for config persistence will expose every field to serialization, including any future runtime fields added without explicit `#[serde(skip)]` annotations.

**Why it happens:**
Adding `derive(Serialize)` to the existing struct is a one-line change that makes it easy to write the config. The developer trusts that `#[serde(skip)]` fields will be excluded — and they are — but new runtime fields added later without careful annotation will silently corrupt the file.

**How to avoid:**
Separate configuration intent from operational state at the type level:
- `RouterConfig` (existing): user-authored intent — peers, route maps, prefix lists. This is what gets serialized to startup config.
- `OperationalState` (existing in `commands.rs`): runtime snapshot for gRPC. Never persisted.
- `BfdSessionState` (new for v2.2): runtime BFD discriminators, timer state, up/down. Never inside `RouterConfig`.

When adding `derive(Serialize)` to `RouterConfig`, audit every field with `#[serde(skip)]` to confirm all runtime fields are covered. Add a test that serializes a `RouterConfig` and verifies the output does not contain runtime-only fields.

**Warning signs:**
- Startup config file contains fields like `is_restarting`, BFD discriminators, or session counters
- Router boots incorrectly because saved config has `is_restarting = true`
- Config diff between running and startup shows operational noise (timer values, etc.) rather than user changes

**Phase to address:**
Config persistence phase — before writing any file I/O code. The type-level separation must exist first.

---

### Pitfall 3: Non-Atomic Config File Write Causes Corrupt Startup Config on Crash

**What goes wrong:**
Writing the startup config with `std::fs::write("/etc/openrouter/startup.toml", toml_bytes)` is not atomic. If the process is killed, loses power, or panics between the file being truncated and the write completing, the startup config is left empty or partially written. The router then fails to start on next boot with a parse error.

**Why it happens:**
`std::fs::write` internally opens the file with `O_WRONLY | O_CREAT | O_TRUNC`, which truncates the file before writing. Any interrupt after truncation but before completion leaves a corrupted file. This is the standard file-overwrite hazard that every config system must handle.

**How to avoid:**
Use an atomic write: write to a temporary file in the same directory, then `std::fs::rename` into place. On Linux, `rename(2)` is atomic for files on the same filesystem. The pattern:

```rust
let tmp_path = config_path.with_extension("toml.tmp");
std::fs::write(&tmp_path, toml_bytes)?;
std::fs::rename(&tmp_path, &config_path)?;
```

The temp file and target must be on the same filesystem (same directory). If they are on different filesystems, `rename` returns `EXDEV` and falls back to a copy — which is no longer atomic.

**Warning signs:**
- Startup config is 0 bytes after an unclean shutdown
- Config loads correctly 99% of the time but occasionally fails to parse at boot
- No `.toml.tmp` file cleanup logic exists in the codebase

**Phase to address:**
Config persistence phase — in the `write_startup_config` function implementation.

---

### Pitfall 4: BFD Discriminator Zero — Initial Packet Demultiplexing

**What goes wrong:**
RFC 5880 §6.3 requires that every BFD session use a unique, nonzero local discriminator. When a new BFD session starts, the peer's `Your Discriminator` field is zero (it does not yet know our discriminator). Until the peer echoes our discriminator back, demultiplexing the initial packets must use the source IP address and port.

If the BFD manager stores sessions in a `HashMap<u32, BfdSession>` keyed only on local discriminator and looks up incoming packets solely by `Your Discriminator`, then initial packets with `Your Discriminator = 0` will not be found in the table. Either the packet is silently dropped (session never comes up) or a new session is created for every incoming packet with zero discriminator (unbounded session table growth, memory exhaustion under a scan attack).

**Why it happens:**
A discriminator-keyed lookup is the correct approach for established sessions (RFC 5880 §6.3: "once the remote system echoes back the local discriminator, all further received packets MUST be demultiplexed using Your Discriminator only"). It is natural to use the same lookup for initial packets, not realizing the zero-discriminator case requires a different path.

**How to avoid:**
Two-phase lookup:
1. If `Your Discriminator != 0`: look up the session by discriminator in the primary table.
2. If `Your Discriminator == 0`: look up the session by `(source_ip, local_port)` using a secondary index. This finds the session we initiated to that peer and associates the initial packet with it.

Ensure the secondary index is bounded: only sessions we explicitly configured can match zero-discriminator packets from an unknown source. Drop zero-discriminator packets from sources not matching any configured peer.

**Warning signs:**
- BFD sessions never reach `Init` state — initial `Down` packets from the peer are dropped
- Session log shows our router sending `Down` packets but never receiving a reply
- Adding a debug print showing discriminator lookup reveals `your_disc = 0` packets being dropped

**Phase to address:**
BFD session management phase — the core packet receive/dispatch loop.

---

### Pitfall 5: BFD Timing — Not Jittering Transmission Interval

**What goes wrong:**
RFC 5880 §6.8.7 requires: "The periodic transmission of BFD Control packets MUST be jittered on a per-packet basis by up to 25%, that is, the interval MUST be reduced by a random value of 0 to 25% of the calculated interval." Without jitter, all BFD sessions restart simultaneously after a reboot and transmit at exactly the same rate, creating burst synchronization. More critically, if the Detect Multiplier is 1, the required jitter is reduced to 0–90% to avoid false detection.

Implementations that use a simple `tokio::time::interval(Duration::from_millis(tx_interval_ms))` create a perfectly periodic timer with no jitter. FRR and Junos both jitter their BFD packets; a non-jittered implementation peering with them may falsely trigger timeouts on the FRR side because the FRR detection timer expects packets to arrive within the jitter window.

**Why it happens:**
`tokio::time::interval` is the most natural timer primitive in Tokio. Adding jitter requires generating a random offset per-tick, which is a small but easy-to-forget detail.

**How to avoid:**
Use `tokio::time::sleep(jittered_duration)` in a loop rather than `interval`. Before each sleep, compute the jittered duration:

```rust
let jitter_fraction = rand::thread_rng().gen_range(0.0..0.25_f64);
let actual_interval = base_tx_interval - Duration::from_secs_f64(
    base_tx_interval.as_secs_f64() * jitter_fraction
);
tokio::time::sleep(actual_interval).await;
```

Add `rand` to dependencies. RFC 5880 §6.8.7 is the reference.

**Warning signs:**
- FRR BFD peer logs "packet timeout" even though our router is transmitting
- All BFD sessions go down simultaneously after startup rather than staggering
- Wireshark capture shows perfectly uniform 300ms intervals with no variation

**Phase to address:**
BFD session management phase — the tx loop implementation.

---

### Pitfall 6: BFD-to-BGP Notification Path — Not Wiring the Failure Signal

**What goes wrong:**
BFD detects a peer failure in under 1 second. But unless BFD explicitly notifies BGP to tear down the session, BGP will continue running until its own hold timer expires (~90 seconds by default). This is the failure mode documented in FRR issue #14266: "BFD session down does not trigger BGP session down" — the BFD daemon detected the failure but `zclient_bfd_session_update` returned "sessions updated: 0" because the interface binding mismatch prevented BGP from being located.

In the actor-based architecture here, BFD is a separate actor communicating via channels. If there is no `BfdDown { peer_addr }` command variant in `RibCommand` or `PeerCommand`, BFD session failure has no path to the BGP FSM. The BGP session remains `Established` until the hold timer fires.

**Why it happens:**
BFD is implemented as a standalone module first (correct approach), but the integration step — registering BGP as a client and wiring the failure notification back — is forgotten or deferred. The BFD module works correctly in isolation but has no effect on BGP behavior.

**How to avoid:**
Before writing any BFD session management code, define the interface that BFD uses to notify BGP:
- Add `BfdPeerDown { peer_addr: IpAddr }` to the `PeerCommand` enum (or route through `ManagementCommand`)
- When a BFD session enters `Down` after being `Up`, send `BfdPeerDown` to the appropriate peer session actor
- The peer session actor transitions the BGP FSM to `Idle` immediately (treat it as a `HoldTimer_Expires` or `TcpConnectionFails` event)

Test the notification path before testing BFD timing: use a mock BFD source that sends `BfdPeerDown` and verify the BGP session tears down within a test.

**Warning signs:**
- BFD session shows as `Down` in `show bfd` output but BGP session remains `Established`
- BGP session only tears down after the hold timer expires (~90s), not within BFD detection time (<1s)
- No `BfdPeerDown` or equivalent command exists in any of the command enums

**Phase to address:**
BFD-BGP integration phase — must be designed before BFD session management to ensure the interface is correct.

---

### Pitfall 7: BFD State Machine Missing the Three-Way Handshake Down Constraint

**What goes wrong:**
RFC 5880 §6.2.1 requires: "once a session has been declared Down, it cannot come back up until the remote end first signals that it is down (by leaving the Up state)." This means: after detecting failure (local state → Down), the session may not re-enter `Up` when it next receives a `Down` packet from the remote — it must go through `Init` first. A naive implementation transitions directly from `Down` to `Up` upon receiving any non-Down packet.

If the implementation allows a direct `Down → Up` transition without the remote signaling its own `Down` first, a split-brain condition is possible: one side believes the session is Up while the other has declared it Down. This causes BGP to announce routes to a peer that is not actually forwarding traffic.

**Why it happens:**
The state diagram from RFC 5880 §6.2 shows four states (Down, Init, Up, AdminDown) but the transition guards are in prose, not in the diagram. Implementors read the diagram and implement transitions without the three-way handshake constraint from the prose section.

**How to avoid:**
Implement BFD state transitions strictly from the RFC §6.8.6 state machine pseudocode, not from the §6.2.1 diagram alone. The key rule: when local state is `Down`, only transition to `Init` (never directly to `Up`). Transition from `Init` to `Up` only upon receiving `Init` or `Up` from the remote. Write a unit test that simulates:
1. Session goes Down
2. Remote sends `Up` packet (should NOT cause local to enter Up — must stay Down or enter Init)
3. Remote sends `Down` packet (local may now enter Init)
4. Remote sends `Init` or `Up` (local may now enter Up)

**Warning signs:**
- BFD session recovers from failure faster than expected (no Init state visible in logs)
- `show bfd` never shows `Init` state during session establishment or recovery
- BGP session re-establishes within 1–2 packet intervals after failure without an observable Init phase

**Phase to address:**
BFD session management phase — state machine implementation.

---

### Pitfall 8: CLI Command Tree Growing Into an Unstructured `match` Chain

**What goes wrong:**
The natural first implementation of a CLI command dispatcher is a `match` on the first token, then nested `match` on the second token, etc.:

```rust
match tokens[0] {
    "show" => match tokens[1] {
        "bgp" => match tokens[2] { ... },
        "neighbors" => ...,
    },
    "clear" => ...,
}
```

This works for 5–10 commands but becomes unmaintainable at 30+ commands. Tab completion requires knowing the valid continuations at each position — if the command tree is implicit in match arms, completion is impossible to implement generically. Every new command requires adding cases in multiple places (dispatch, completion, help text).

**Why it happens:**
The match-chain approach is the path of least resistance for getting a CLI working quickly. It feels like scaffolding that can be cleaned up later — but the cleanup becomes harder as more commands are added, and tab completion cannot be bolted on after the fact without a tree structure.

**How to avoid:**
Define the command tree explicitly as a data structure before writing any dispatch code:

```rust
struct CommandNode {
    keyword: &'static str,
    description: &'static str,
    children: Vec<CommandNode>,
    handler: Option<fn(&[&str], &ManagementChannel) -> String>,
}
```

Tab completion traverses this tree to find valid continuations at the cursor position. Help text is generated from `description` fields. Dispatch walks the tree to find the matching handler. `rustyline`'s `Completer` trait implementation iterates `children` at the current token position. This structure allows adding new commands in one place.

**Warning signs:**
- Tab completion is planned as "a future feature" rather than designed in from the start
- Command dispatch is a series of `if line.starts_with("show bgp")` checks
- Adding a new subcommand requires changes in 3+ separate code sections

**Phase to address:**
CLI scaffolding phase — command tree structure must be defined before any commands are implemented.

---

### Pitfall 9: Config Diff Operates on Serialized Text Rather Than Typed Structs

**What goes wrong:**
The "diff running vs startup" feature is commonly implemented by:
1. Serializing running config to TOML
2. Serializing startup config to TOML
3. Performing a line-by-line text diff

This produces unstable output: TOML serialization order is not guaranteed for HashMaps, optional fields may appear or not appear depending on their values, and comment-only changes between the files cause false diffs. Users see noise diffs that report changes when nothing meaningful changed.

**Why it happens:**
Text diff is easy to implement and produces output that looks like a `diff` command. The instability only becomes apparent when testing with configs that have optional fields or reordered peers.

**How to avoid:**
Implement diff at the struct level: compare `RouterConfig` fields directly and report semantic changes. The output should describe what changed ("peer 10.0.0.2 added", "hold-time changed from 90 to 60"), not which lines are different. If text diff is used at all (for a literal `show diff` command), normalize the config before serializing: sort peer list by address, sort prefix-list entries by seq number, sort route-map entries by seq number. TOML serialization of sorted structs is stable.

**Warning signs:**
- `show diff` reports changes after a config reload even though no user changes were made
- Diff output changes depending on the order peers were added to the config
- Optional fields with default values appear/disappear in diff output inconsistently

**Phase to address:**
Config persistence phase — diff implementation.

---

### Pitfall 10: BFD Interop with FRR — Wrong UDP Source Port

**What goes wrong:**
RFC 5881 §4 (BFD for IPv4 and IPv6 Single Hop) requires: "BFD Control packets MUST be sent with a destination UDP port of 3784" and "the source port MUST be in the range 49152–65535." Implementations frequently use a fixed source port (e.g., 3784) for both source and destination.

FRR validates the source port range. If source port is outside 49152–65535, FRR silently drops the packet. The BFD session appears to transmit correctly (packets are sent) but FRR never responds, and the session never leaves `Down` state from FRR's perspective.

Additionally, RFC 5881 requires BFD packets to be sent with IP TTL of 255 for single-hop BFD and validated as TTL 254+ on receipt. FRR enforces TTL validation; if our implementation sends with the default kernel TTL (64 or 128), FRR will drop our packets.

**Why it happens:**
The destination port 3784 is well-known and documented. The source port range requirement is in RFC 5881 (a separate RFC from the base RFC 5880) and is less prominent. TTL requirements are also in RFC 5881 §5, which implementors read less carefully than the main BFD RFC.

**How to avoid:**
Bind the BFD UDP socket to a source port in the range 49152–65535. Use `socket2` (already in dependencies) to set `IP_TTL = 255` on the socket before sending. On receive, check that the incoming packet TTL is 254 or higher (the kernel provides this via `IP_RECVTTL` / `IPV6_RECVHOPLIMIT` socket options). The socket2 crate supports both TTL-setting and TTL-receiving. Write a unit test that verifies the encoded packet uses a source port in the valid range.

**Warning signs:**
- BFD sends packets (visible in Wireshark) but FRR never replies
- FRR `show bfd peer` shows the peer but session state is always `Down`
- Wireshark shows source port 3784 on transmitted BFD control packets
- `tcpdump -v` shows TTL 64 on outgoing BFD packets

**Phase to address:**
BFD session management phase — socket setup before any interop testing.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Inline match chain for CLI dispatch instead of a command tree | Gets commands working in a day | Tab completion impossible without complete rewrite; adding commands requires touching 3+ locations | Never — tree costs 2 hours upfront, saves days later |
| Blocking readline on the async runtime directly (no `spawn_blocking`) | No threading complexity | BGP sessions drop under load when CLI blocks worker thread | Never |
| `std::fs::write` for startup config (non-atomic) | Simple one-liner | Corrupt startup config after power loss or crash | Only for ephemeral test configs where loss is acceptable |
| Text-based config diff | Easy to implement | Unstable output, false diffs, confusing to users | Only in debug/diagnostic mode clearly labeled as unstable |
| Adding `#[serde(skip)]` fields to `RouterConfig` for BFD runtime state | Avoids a new struct | Every serialization of `RouterConfig` must be audited; fields without `skip` corrupt the file | Never — BFD runtime state belongs in a separate struct |
| BFD session state in `RouterConfig` | Convenient colocation | Restart behavior depends on runtime state that was incorrectly persisted | Never |
| Fixed source UDP port 3784 for BFD | Simple socket setup | FRR drops all packets; interop test permanently broken | Never |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| FRR BFD peer | Source UDP port outside 49152–65535 range — FRR silently drops packets, session never comes up | Bind to ephemeral port in 49152–65535; use `socket2` for explicit binding |
| FRR BFD peer | TTL < 255 on transmitted packets — FRR §5881 TTL validation drops the packet | Set `IP_TTL = 255` via `socket2` before first send |
| FRR BFD strict-mode | BFD session goes Down, BGP tears down and re-establishes before BFD recovers | Only re-allow BGP session after BFD returns to Up; implement BFD "strict mode" flag per peer |
| FRR BFD + BGP integration | BFD detects failure but BGP hold timer fires independently — 90s delay before BGP tears down | Wire `BfdPeerDown` notification directly to BGP FSM; do not rely on hold timer |
| rustyline + tokio | Calling `readline` directly in async context blocks worker thread | Use `spawn_blocking`; communicate via `blocking_send`/`blocking_recv` on mpsc/oneshot channels |
| Config persistence + gRPC EditConfig | `EditConfig` updates `current_config` in Router event loop but does not persist to disk unless explicitly triggered | Distinguish "apply" (update running config) from "commit" (persist to startup config) |
| TOML serialization order | `HashMap`-backed fields serialize in nondeterministic order; diff output is unstable | Sort all ordered fields (peers, prefix-list entries, route-map entries) before serializing |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| BFD tx loop using `interval` without jitter | All BFD sessions transmit simultaneously; burst on tick | Use `sleep` with per-packet random jitter of 0–25% of interval | Becomes visible when more than ~10 BFD sessions run concurrently |
| CLI command blocks waiting for RIB query result synchronously inside `spawn_blocking` | Long `show bgp summary` blocks CLI prompt for seconds during bulk route receipt | Use `oneshot` channel + `blocking_recv` with a timeout; print partial results if timeout fires | Not a correctness issue at lab scale; UX degrades with large RIBs |
| BFD session table linear scan on zero-discriminator lookup | Slow initial packet association when many BFD sessions are configured | Secondary `HashMap<IpAddr, SessionId>` for peer-address lookup | Beyond ~100 concurrent BFD sessions |

---

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Accepting BFD packets from any source IP without configured-peer check | Session hijacking: attacker sends forged `Down` packet to tear down BGP | Only accept BFD from configured peer addresses; drop zero-discriminator packets from unknown sources |
| Config file write without checking file permissions | Startup config may be world-readable, exposing TCP-MD5 passwords | Create config file with mode 0600; verify with `std::fs::set_permissions` after write |
| CLI `exec` or shell escape commands (e.g., `debug exec`) | Privilege escalation if process runs as root | Do not implement shell access commands in the CLI; all commands route through typed handlers |
| BFD without TTL check (RFC 5881 §5) | Off-link attacker can send forged BFD Down packets | Enable `IP_RECVTTL`; reject packets with TTL < 254 for single-hop BFD |

---

## "Looks Done But Isn't" Checklist

- [ ] **CLI readline integration:** Readline runs in `spawn_blocking`, communicates via `blocking_send`/`blocking_recv` — not called directly from async context. Verified by running a `show bgp summary` while a BGP session is under traffic load and confirming no keepalive drops.
- [ ] **CLI tab completion:** Completions are generated from the same command tree data structure used for dispatch — not hardcoded strings. Adding a new command updates completion automatically.
- [ ] **Config save is atomic:** `write_startup_config` uses write-to-temp + `rename`, not `std::fs::write` directly to the config path. Verified by checking the implementation, not just the interface.
- [ ] **Config Serialize audit:** `RouterConfig` with `derive(Serialize)` has been audited: every runtime-only field has `#[serde(skip)]`. A test serializes a config and checks the TOML output does not contain `is_restarting` or BFD runtime fields.
- [ ] **Config diff stability:** Serializing the same `RouterConfig` twice produces identical TOML output. Diff output on an unmodified config shows no changes.
- [ ] **BFD zero-discriminator:** Initial BFD packets (Your Discriminator = 0) are demultiplexed by source IP, not dropped. A unit test sends a packet with `your_discriminator = 0` and verifies it is associated with the correct session.
- [ ] **BFD jitter:** The BFD tx loop uses per-packet random jitter of 0–25%. Wireshark capture or a timer log confirms non-uniform intervals.
- [ ] **BFD TTL:** Outgoing BFD packets have TTL=255. Incoming packets with TTL < 254 are dropped. Both verified with socket2 TTL test.
- [ ] **BFD source port:** Outgoing BFD control packets have source port in 49152–65535. A unit test or integration log confirms the source port.
- [ ] **BFD three-way handshake:** State machine never transitions directly from `Down` to `Up`. A unit test verifies `Down → Init → Up` sequence.
- [ ] **BFD-to-BGP notification:** When BFD session goes Down, the BGP session for that peer tears down within 1 second (not 90 seconds). Verified by integration test with FRR peer: disconnect the BFD path and confirm BGP tears down within detection time.

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| Readline blocking the runtime | MEDIUM | Move CLI to `spawn_blocking`; replace all `await` calls inside the CLI loop with `blocking_recv`/`blocking_send` equivalents |
| Corrupt startup config from non-atomic write | LOW | Add temp-file + rename pattern to `write_startup_config`; implement `backup_startup_config` that saves a `.bak` before each write |
| BFD sessions never coming up (source port / TTL) | LOW | Set explicit source port via `socket2::Socket::bind` to ephemeral range; add `set_ttl(255)` call before first send |
| BFD failure not triggering BGP teardown | LOW | Add `BfdPeerDown` command variant; wire BFD session Down handler to send it to the peer actor |
| CLI command tree becoming a match chain | HIGH | Refactor into a `CommandNode` tree before adding the 10th command; tab completion requires a tree anyway — deferring forces a complete rewrite |
| Runtime fields in startup config | MEDIUM | Add `#[serde(skip)]` to all runtime fields; write a round-trip serialize/deserialize test that checks no runtime fields survive persistence |
| BFD three-way handshake implemented wrong | MEDIUM | Rewrite state transition function from RFC 5880 §6.8.6 pseudocode verbatim; add state-machine unit tests for all transition scenarios |

---

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| Readline blocking async runtime | CLI scaffolding (Phase 1 of CLI work) | BGP keepalives continue at normal rate while CLI is blocking on readline; confirmed in integration test |
| CLI command tree as match chain | CLI scaffolding (Phase 1 of CLI work) | Tab completion works on first subcommand before any commands dispatch; tree structure exists in code |
| Config fields not cleanly separated (runtime vs intent) | Config persistence setup (Phase 1 of persistence work) | `RouterConfig` serializes to TOML without runtime fields; test verifies output |
| Non-atomic config file write | Config persistence setup (Phase 1 of persistence work) | `write_startup_config` uses temp+rename; code review |
| Config diff unstable | Config diff implementation | Round-trip serialize/deserialize produces identical TOML; diff on unchanged config shows nothing |
| BFD zero-discriminator demultiplexing | BFD session management | Unit test: packet with `your_disc=0` from a configured peer address is associated with correct session |
| BFD tx jitter missing | BFD session management | Timer log shows non-uniform intervals; Wireshark confirms |
| BFD TTL / source port (FRR interop) | BFD session management (socket setup) | FRR `show bfd peer` shows session as Up; verified before any other interop testing |
| BFD state machine three-way handshake | BFD session management | Unit test: `Down → Init → Up` sequence enforced; no `Down → Up` direct transition |
| BFD failure not wired to BGP FSM | BFD-BGP integration | Integration test: BFD link failure → BGP tears down within detection time (<1s), not hold timer (~90s) |
| Config serialize exposes runtime fields | Config persistence + BFD integration | Regression test serializes config after BFD sessions established; no BFD runtime state in output |

---

## Sources

- [RFC 5880 — Bidirectional Forwarding Detection (BFD)](https://www.rfc-editor.org/rfc/rfc5880) (HIGH — state machine, discriminator rules, jitter requirement, timing constraints)
- [RFC 5881 — BFD for IPv4 and IPv6 Single Hop](https://www.rfc-editor.org/rfc/rfc5881) (HIGH — UDP port 3784, source port range 49152–65535, TTL=255 requirement)
- [RFC 5882 — Generic Application of BFD](https://www.rfc-editor.org/rfc/rfc5882) (HIGH — BGP integration rules, iBGP-BFD interaction warning, failure notification)
- [FRR issue #14266 — BFD session down does not trigger BGP session down](https://github.com/FRRouting/frr/issues/14266) (HIGH — confirmed BFD-BGP notification failure root cause: interface binding mismatch)
- [FRR issue #16186 — BGP BFD strict mode not working](https://github.com/FRRouting/frr/issues/16186) (MEDIUM — BFD strict mode integration with BGP session re-establishment)
- [Tokio docs — spawn_blocking](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) (HIGH — blocking thread pool for synchronous I/O in async context)
- [Tokio issue #2466 — Stdin can block shutdown](https://github.com/tokio-rs/tokio/issues/2466) (HIGH — confirmed stdin blocking runtime issue)
- [Alice Ryhl — Async: What is blocking?](https://ryhl.io/blog/async-what-is-blocking/) (HIGH — canonical reference for what operations require spawn_blocking)
- [Rust users forum — Line editor in Async App](https://users.rust-lang.org/t/line-editor-reedline-rustyline-in-async-ratatui-app/116662) (MEDIUM — confirmed rustyline blocks async runtime, spawn_blocking required)
- Codebase inspection: `src/router.rs`, `src/config/types.rs`, `src/management/commands.rs`, `Cargo.toml` (HIGH — direct review of existing actor structure, ManagementCommand variants, RouterConfig fields)

---

*Pitfalls research for: OpenRouter v2.2 — Interactive CLI, configuration persistence, BFD (RFC 5880)*
*Researched: 2026-03-23*
