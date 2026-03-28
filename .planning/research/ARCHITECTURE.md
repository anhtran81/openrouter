# Architecture Research

**Domain:** GitHub publishing readiness for a Rust BGP router (v3.0 polish milestone)
**Researched:** 2026-03-28
**Confidence:** HIGH — based on direct inspection of the existing codebase (27,500 LOC, 734 tests, 6 milestones shipped) and verified GitHub Actions patterns

---

## Standard Architecture

### System Overview

v3.0 is not a new system architecture. It is a set of publishing artifacts that attach to the
existing codebase without altering any BGP protocol logic. The diagram below shows where each
publishing deliverable integrates.

```
┌─────────────────────────────────────────────────────────────────────┐
│                     EXISTING CODEBASE (protocol unchanged)           │
│                                                                      │
│  src/lib.rs — library crate root (16 pub modules)                   │
│  src/main.rs — daemon binary entry point                            │
│  src/bin/cli/main.rs — CLI binary entry point                       │
│  proto/openrouter.proto — gRPC service definition                   │
│  build.rs — tonic_prost_build codegen (auto-runs on cargo build)    │
│  Cargo.toml — package manifest                                       │
│  labs/ — Containerlab topologies and test scripts                   │
│  tests/ — integration test suite (session_isolation.rs)             │
└─────────────────────────────────────────────────────────────────────┘
            │
            │  v3.0 attaches publishing artifacts — no protocol changes
            │
  ┌─────────┴──────────┬────────────────┬────────────────────────────┐
  ▼                    ▼                ▼                            ▼
┌────────────┐  ┌────────────┐  ┌──────────────┐  ┌──────────────────┐
│ CI Pipeline│  │  Release   │  │ Docs &       │  │  Code Hygiene    │
│            │  │ Packaging  │  │ Examples     │  │  (in-place)      │
│.github/    │  │            │  │              │  │                  │
│ workflows/ │  │Cargo.toml  │  │README.md     │  │src/ dead code    │
│  ci.yml    │  │ metadata   │  │CHANGELOG.md  │  │pub visibility    │
│  release.yml│ │release.yml │  │LICENSE       │  │error handling    │
│            │  │ binary     │  │examples/     │  │.gitignore        │
│            │  │ upload     │  │labs/demo/    │  │                  │
└────────────┘  └────────────┘  └──────────────┘  └──────────────────┘
```

### Component Responsibilities

| Component | Responsibility | Status |
|-----------|----------------|--------|
| `src/` (all modules) | BGP protocol — DO NOT MODIFY protocol logic in v3.0 | Existing, ~27,500 LOC |
| `Cargo.toml` | Package manifest — add description, license, categories, keywords, repository, readme | Existing, needs metadata |
| `build.rs` | Proto codegen — unchanged | Existing, complete |
| `labs/` | Containerlab topologies — add `labs/demo/` subdirectory, keep all existing labs | Existing, extend |
| `.gitignore` | Repo hygiene — add `.planning/` and `labs/openrouter-binary` exclusions | Existing, incomplete |
| `.github/workflows/` | CI and release automation — entire new directory | New |
| `README.md` | Project entry point — feature matrix, quickstart, topology diagram | New |
| `CHANGELOG.md` | Consolidated 6-milestone history in Keep a Changelog format | New |
| `LICENSE` | Dual MIT/Apache-2.0 | New |
| `examples/` | Standalone config files for common BGP topologies | New |

---

## Recommended Project Structure

Target state after v3.0 — only new and modified files shown:

```
openrouter/
├── .github/
│   └── workflows/
│       ├── ci.yml                    # NEW: build, test, clippy, fmt — triggers on push/PR
│       └── release.yml               # NEW: binary packaging — triggers on version tags
│
├── examples/
│   ├── basic-ebgp.toml               # NEW: minimal two-peer eBGP config
│   ├── route-reflector.toml          # NEW: iBGP with route reflector topology
│   ├── dual-stack.toml               # NEW: IPv4 + IPv6 dual-stack config
│   └── security-hardened.toml        # NEW: GTSM + TCP-MD5 + RPKI config
│
├── labs/
│   ├── demo/                         # NEW: one-command demo topology
│   │   ├── topology.clab.yml         # NEW: minimal 1-FRR-peer demo
│   │   ├── openrouter.toml           # NEW: demo config
│   │   ├── frr/                      # NEW: FRR peer config for demo
│   │   │   ├── frr.conf
│   │   │   └── daemons
│   │   └── run-demo.sh               # NEW: single command to build, deploy, verify
│   ├── frr/                          # Existing — unchanged
│   ├── frr-2/                        # Existing — unchanged
│   ├── topology.clab.yml             # Existing — unchanged
│   ├── topology-ipv6.clab.yml        # Existing — unchanged
│   ├── topology-auth.clab.yml        # Existing — unchanged
│   ├── topology-gr.clab.yml          # Existing — unchanged
│   └── ... (all existing labs)       # Existing — unchanged
│
├── src/
│   └── ... (all modules)             # Existing — in-place hygiene only, no structural changes
│
├── tests/
│   └── session_isolation.rs          # Existing — unchanged
│
├── proto/
│   └── openrouter.proto              # Existing — unchanged
│
├── .gitignore                        # MODIFIED: add .planning/, labs/openrouter-binary,
│                                     #   labs/openrouter-cli-binary
├── build.rs                          # Existing — unchanged
├── Cargo.toml                        # MODIFIED: add publishing metadata fields
├── Cargo.lock                        # Existing — unchanged
├── CHANGELOG.md                      # NEW: consolidated from 6 milestones
├── LICENSE                           # NEW: MIT OR Apache-2.0 (SPDX dual)
└── README.md                         # NEW: project entry point
```

### Structure Rationale

- **`.github/workflows/`:** The only location GitHub Actions scans for workflow files. Two files instead of one keeps CI (every push) and release (tags only) concerns independent — separate triggers, separate job graphs, separate failure consequences.
- **`examples/`:** Standalone TOML configs, not Containerlab topologies. They document how to configure OpenRouter for common scenarios without requiring Containerlab to be installed. Cargo convention for example artifacts; immediately discoverable at repo root level.
- **`labs/demo/`:** A simpler, isolated topology for first-time users. Kept separate from the existing comprehensive ISP lab so the demo can be minimal (1 FRR peer, eBGP only) without removing existing lab richness.
- **`src/` structure unchanged:** All v3.0 source changes are in-place hygiene (dead code removal, pub visibility audit, error handling consistency). No new modules, no new directories, no structural changes.

---

## Architectural Patterns

### Pattern 1: Cargo Metadata as Publishing Contract

**What:** The `[package]` section of `Cargo.toml` is the publishing interface. It controls what `cargo install --git`, `cargo doc`, and tooling display.

**When to use:** Required for any Rust project being published publicly.

**Trade-offs:** All metadata is in one file. Purely additive — no existing functionality changes.

**Required additions:**

```toml
[package]
name = "openrouter"
version = "1.0.0"          # bump from 0.1.0 to 1.0.0 at v3.0 release
edition = "2021"
description = "A BGP-4 router in Rust — dual-stack, RFC-compliant, peers with FRR and BIRD"
license = "MIT OR Apache-2.0"
repository = "https://github.com/USER/openrouter"
keywords = ["bgp", "networking", "router", "routing", "rfc4271"]
categories = ["network-programming", "command-line-utilities"]
readme = "README.md"

[profile.release]
strip = true               # reduces binary from ~40MB to ~8-12MB
```

**Cargo.toml already has:** Both `[[bin]]` entries (`openrouter` and `openrouter-cli`), which makes both binaries installable via `cargo install --git`.

### Pattern 2: Split CI / Release Workflows

**What:** Two separate GitHub Actions workflow files with different trigger conditions.

**When to use:** Any project that runs tests frequently and also produces release binaries. Merging them into one file forces per-step `if: startsWith(github.ref, 'refs/tags/')` guards that make the file confusing and waste runner time on non-release pushes.

**Trade-offs:** Two files to maintain. Worth it — the concerns are categorically different.

**CI workflow (`.github/workflows/ci.yml`):**

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:
    branches: [main]

env:
  CARGO_TERM_COLOR: always

jobs:
  check:
    name: Build & Test
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - uses: Swatinem/rust-cache@v2
      - name: Format check
        run: cargo fmt --check
      - name: Clippy
        run: cargo clippy -- -D warnings
      - name: Test
        run: cargo test --all
```

**Release workflow (`.github/workflows/release.yml`):**

```yaml
name: Release

on:
  push:
    tags: ['v*']

jobs:
  build:
    name: Build ${{ matrix.target }}
    runs-on: ubuntu-latest
    strategy:
      matrix:
        target:
          - x86_64-unknown-linux-gnu
          - x86_64-unknown-linux-musl
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: ${{ matrix.target }}
      - uses: Swatinem/rust-cache@v2
      - name: Install musl tools
        if: matrix.target == 'x86_64-unknown-linux-musl'
        run: sudo apt-get install -y musl-tools
      - name: Build
        run: cargo build --release --target ${{ matrix.target }}
      - name: Rename binary
        run: |
          cp target/${{ matrix.target }}/release/openrouter \
             openrouter-${{ matrix.target }}
      - uses: softprops/action-gh-release@v1
        with:
          files: openrouter-${{ matrix.target }}
```

**Important note on `build.rs`:** The proto codegen runs automatically during `cargo build` and `cargo test`. The `Swatinem/rust-cache@v2` action caches `~/.cargo/registry` and the full `target/` directory including `OUT_DIR` codegen outputs — subsequent CI runs do not regenerate protos from scratch. No special CI configuration is needed for the build script.

### Pattern 3: One-Command Demo Topology

**What:** A minimal Containerlab topology in `labs/demo/` that a first-time user can run with a single script to see OpenRouter establish a BGP session, exchange routes, and respond to CLI queries.

**When to use:** Any networking project with complex prerequisites. The full ISP lab (5 FRR peers, 4 topology variants, multiple test scripts) is too much for a first impression.

**Trade-offs:** A second, simpler topology to maintain. Kept intentionally minimal (1 FRR peer, eBGP only, no auth, no IPv6) so it stays easy to update when the binary changes.

**Demo script design (`labs/demo/run-demo.sh`):**
```bash
#!/bin/bash
set -e
cd "$(dirname "$0")/../.."          # repo root
cargo build --release
cp target/release/openrouter labs/demo/openrouter-binary
cd labs/demo
sudo containerlab deploy -t topology.clab.yml
sleep 30
# Verify: check BGP summary on FRR peer
sudo docker exec clab-openrouter-demo-frr-1 vtysh -c "show bgp summary"
echo "Demo running. OpenRouter CLI:"
echo "  sudo docker exec -it clab-openrouter-demo-openrouter openrouter-cli"
```

This is the same pattern as the existing `labs/run-tests.sh` — no new tool dependencies.

### Pattern 4: CHANGELOG as Curated History

**What:** A single `CHANGELOG.md` at repo root following Keep a Changelog format, summarizing 6 milestones (v1.0 through v2.3) as user-facing release notes.

**When to use:** Any project publishing publicly for the first time after private development.

**Trade-offs:** Must be authored manually from `.planning/milestones/` audit files. Not auto-generated. That is intentional — `.planning/` phase logs are implementation artifacts; CHANGELOG is the public-facing version history.

**Do not expose:** `.planning/` directory contents. They contain GSD planning process artifacts (phase plans, session logs, STATE.md) with no value to external users.

---

## Data Flow

### CI Pipeline Data Flow

```
Developer push to main (or PR opened)
        ↓
GitHub triggers ci.yml
        ↓
┌───────────────────────────────────────────────────┐
│  ubuntu-latest runner                             │
│                                                   │
│  actions/checkout@v4                              │
│        ↓                                          │
│  dtolnay/rust-toolchain@stable                    │
│        ↓                                          │
│  Swatinem/rust-cache@v2  (restores target/ cache) │
│        ↓                                          │
│  cargo fmt --check  →  PASS/FAIL                  │
│  cargo clippy -D warnings  →  PASS/FAIL           │
│  cargo test --all  →  PASS/FAIL (734 tests)       │
└───────────────────────────────────────────────────┘
        ↓
GitHub PR status check: blocks merge on any failure
```

### Release Pipeline Data Flow

```
Developer: git tag v1.0.0 && git push --tags
        ↓
GitHub triggers release.yml (tags: v*)
        ↓
┌─────────────────────────────────────────┐
│  Matrix runs in parallel:               │
│                                         │
│  [x86_64-unknown-linux-gnu]             │
│  cargo build --release --target gnu     │
│  → target/gnu/release/openrouter        │
│                                         │
│  [x86_64-unknown-linux-musl]            │
│  apt install musl-tools                 │
│  cargo build --release --target musl   │
│  → target/musl/release/openrouter       │
└─────────────────────────────────────────┘
        ↓
softprops/action-gh-release uploads both binaries
        ↓
GitHub Release page (auto-created by tag push):
  openrouter-x86_64-unknown-linux-gnu
  openrouter-x86_64-unknown-linux-musl
        ↓
Users: curl download  OR  cargo install --git URL
```

### Build System Data Flow (existing, unchanged)

```
proto/openrouter.proto
        ↓  (build.rs runs tonic_prost_build at cargo build time)
$OUT_DIR/openrouter.pb.rs    (generated, not checked in)
        ↓  (include_proto! macro in src/management/server.rs)
src/management/  — gRPC server implementation
```

This chain is already correct and requires no CI configuration beyond `cargo build` / `cargo test`. The `Swatinem/rust-cache@v2` action caches the full `target/` directory so `OUT_DIR` contents survive between CI runs.

### Key Integration Data Flows

1. **`cargo install --git`:** Reads `Cargo.toml` `[[bin]]` entries. Both `openrouter` (daemon) and `openrouter-cli` (CLI) are already declared. Build script runs automatically. Works today once `Cargo.toml` has `repository` metadata.

2. **Demo topology:** `labs/demo/run-demo.sh` builds from source, copies binary, deploys Containerlab, waits 30 seconds, verifies BGP session. User sees a working BGP exchange in under 2 minutes.

3. **`cargo doc`:** Runs against the library crate (`src/lib.rs` and all `pub` modules). Dead code and unexported items removed during hygiene reduce doc noise. Doc comments on key public types become the API documentation.

4. **`.gitignore` → binary exclusion:** The `labs/openrouter-binary` and `labs/openrouter-cli-binary` files are currently committed (visible as tracked files). They must be removed from git tracking with `git rm --cached` and added to `.gitignore` before the repo is published.

---

## Build Order for v3.0 Phases

The publishing deliverables have dependencies that dictate implementation order:

```
Phase 1: Code Hygiene & Repo Structure
    ↓  (clippy must be clean before CI adds -D warnings)
    ↓  (committed binaries must be removed before .gitignore blocks them)
    ↓  (dead pub items removed before cargo doc generates docs)
Phase 2: CI Pipeline
    ↓  (CI must pass before any subsequent change is "safe to merge")
    ↓  (clippy -D warnings requires Phase 1 to complete first)
Phase 3: README + CHANGELOG + LICENSE + Examples
    ↓  (README references examples and demo topology)
    ↓  (CI validates everything added in this phase)
Phase 4: Release Packaging
    ↓  (requires clean CI — Phase 2)
    ↓  (Cargo.toml version bump is the release trigger)
Phase 5: Demo Topology
         (no hard dependency on phases 1-4; can overlap with Phase 3-4)
         (benefits from CI existing so the demo is automatically verified)
```

**Why this order:**
- Code hygiene first because `cargo clippy -D warnings` in CI (Phase 2) will fail if existing warnings are not cleared first. The two phases cannot be swapped.
- CI second because every subsequent phase benefits from automatic regression detection. Adding README, examples, or demo code after CI exists means CI catches broken configs.
- Docs/examples third because README is the synthesis document — it references features, examples, and the demo topology. Writing it when all referenced artifacts exist is more accurate.
- Release packaging fourth because it requires a final Cargo.toml version bump and a working CI. The release workflow is only useful when the project is otherwise complete.
- Demo topology is largely independent but should be validated after CI exists.

---

## Component Boundaries: New vs Modified

| Component | Status | What Changes |
|-----------|--------|--------------|
| `.github/workflows/ci.yml` | **NEW** | Push/PR triggered CI: fmt, clippy, test |
| `.github/workflows/release.yml` | **NEW** | Tag-triggered release: gnu + musl binary upload |
| `README.md` | **NEW** | Feature matrix, quickstart, architecture diagram, lab topology |
| `CHANGELOG.md` | **NEW** | Consolidated v1.0-v2.3 history, Keep a Changelog format |
| `LICENSE` | **NEW** | MIT OR Apache-2.0 dual license |
| `examples/` | **NEW** | 4 TOML config files covering common topologies |
| `labs/demo/` | **NEW** | 1-peer demo topology with run script |
| `Cargo.toml` | **MODIFIED** | Add: description, license, repository, keywords, categories, readme; bump version to 1.0.0; add `[profile.release] strip = true` |
| `.gitignore` | **MODIFIED** | Add: `.planning/`, `labs/openrouter-binary`, `labs/openrouter-cli-binary` |
| `src/` (all modules) | **MODIFIED in-place** | Dead code removal, pub visibility audit, error handling consistency — no structural changes |
| `build.rs` | Unchanged | |
| `proto/openrouter.proto` | Unchanged | |
| `labs/` (existing) | Unchanged | All existing topologies and test scripts preserved |
| `tests/session_isolation.rs` | Unchanged | |

**Not exposed in published repo:**
- `.planning/` — GSD planning artifacts (add to .gitignore)
- `labs/openrouter-binary`, `labs/openrouter-cli-binary` — pre-built binaries (remove from tracking, add to .gitignore)
- `target/` — build artifacts (already in .gitignore)

---

## Scaling Considerations

Publishing features are static artifacts. Relevant scaling concern is CI runtime, not user load.

| Concern | Current State | After v3.0 | Approach |
|---------|--------------|------------|----------|
| `cargo test` runtime | ~30s locally (734 tests) | Same | `Swatinem/rust-cache@v2` caches compiled deps; first CI run ~3-4 min, subsequent ~30-60s |
| `cargo clippy` noise | Unknown (never enforced) | Must be zero | Fix all warnings in Phase 1 before adding `-D warnings` to CI |
| Release binary size | ~40-80MB (debug) | ~8-12MB (release + strip) | `[profile.release] strip = true` in Cargo.toml |
| Release build matrix | N/A | 2 targets (gnu + musl) | Musl adds ~5 min for musl-tools install; runs in parallel with gnu |
| Demo topology startup | ~30s (matches existing labs) | Same | Fixed `sleep 30` in demo script; matches existing `run-tests.sh` pattern |

---

## Anti-Patterns

### Anti-Pattern 1: Publishing `.planning/` to GitHub

**What people do:** Commit all project files including GSD planning artifacts — phase plans, milestone audits, STATE.md, config.json.

**Why it's wrong:** Planning artifacts are implementation process logs written for the author, not the reader. They contain work-in-progress notes, internal vocabulary, and session-specific context. Exposing them signals that the project is a work log, not a finished tool. They also inflate repo size with large markdown files that external users will never read.

**Do this instead:** Add `.planning/` to `.gitignore`. The `CHANGELOG.md` synthesizes all 6 milestones into user-facing release notes. The `README.md` provides the conceptual architecture documentation that matters to external readers.

### Anti-Pattern 2: Committed Binaries in labs/

**What people do:** The `labs/openrouter-binary` and `labs/openrouter-cli-binary` files are pre-built binaries committed directly to the repo. This was a pragmatic shortcut during development (Containerlab bind-mounts the binary into the container).

**Why it's wrong:** Committed binaries bloat the repo (40-80MB each), break cross-platform users (Linux-only binary, no macOS/ARM), go stale silently when protocol code changes, and create confusing git diffs. A GitHub clone becomes hundreds of MB.

**Do this instead:** Document in `labs/README.md` that users must build first: `cargo build --release && cp target/release/openrouter labs/openrouter-binary`. The demo script (`labs/demo/run-demo.sh`) automates this step. Add both binary paths to `.gitignore` and remove them from tracking with `git rm --cached labs/openrouter-binary labs/openrouter-cli-binary`.

### Anti-Pattern 3: Single CI Workflow with Tag Conditionals

**What people do:** One `ci.yml` file with `if: startsWith(github.ref, 'refs/tags/')` guards on release steps.

**Why it's wrong:** Tag-conditional steps run (and are evaluated as skipped) on every non-tag push. The workflow file becomes hard to read. CI and release have fundamentally different triggers, different job structures, and different failure consequences.

**Do this instead:** `ci.yml` triggers on `push: branches: [main]` and `pull_request`. `release.yml` triggers on `push: tags: ['v*']`. Each is self-contained and independently debuggable.

### Anti-Pattern 4: Adding `cargo clippy -D warnings` Before Fixing Warnings

**What people do:** Add `-D warnings` to the CI workflow while existing warnings still exist in the codebase, causing CI to fail immediately on the first run.

**Why it's wrong:** The fix-warnings step and the add-to-CI step have a strict dependency. Swapping them causes days of "CI is broken" before anyone can merge code.

**Do this instead:** Phase 1 (code hygiene) fixes all existing warnings. Phase 2 (CI pipeline) then adds `-D warnings` knowing the baseline is clean.

---

## Integration Points

### External Services

| Service | Integration Pattern | Notes |
|---------|---------------------|-------|
| GitHub Actions | YAML workflow files in `.github/workflows/` | Scanned automatically; no configuration UI needed |
| `dtolnay/rust-toolchain` | `uses:` in workflow step | Preferred over `actions-rs/toolchain`; actively maintained; stable channel |
| `Swatinem/rust-cache@v2` | `uses:` in workflow step | Caches `~/.cargo/registry` and `target/`; handles `OUT_DIR` codegen cache correctly |
| `softprops/action-gh-release@v1` | `uses:` in release workflow | Creates/updates GitHub Release, uploads files; triggered by the tag push itself |
| Containerlab | Shell script + `clab` binary installed on host | Existing pattern; demo follows same conventions as `labs/run-tests.sh` |

### Internal Boundaries

| Boundary | Communication | Notes |
|----------|---------------|-------|
| `Cargo.toml` version → release tag | Tag must match version: `v1.0.0` tag for version `1.0.0` | Convention only; no enforcement mechanism |
| `build.rs` → CI | `tonic_prost_build` runs automatically on `cargo build`/`cargo test` | No special CI step needed; `rust-cache` preserves generated files |
| `labs/demo/run-demo.sh` → binary | Script runs `cargo build --release` then copies binary | Script uses relative path from repo root; must document the run location |
| `labs/openrouter-binary` → `.gitignore` | Binary must be removed from git tracking before `.gitignore` takes effect | Requires `git rm --cached`; `.gitignore` alone does not un-track committed files |
| `src/` dead code → `cargo doc` | Public items with doc comments appear in generated docs; dead `pub` items add noise | `cargo doc --no-deps --open` is the verification command during hygiene phase |
| `clippy -D warnings` → Phase 1 | CI step depends on Phase 1 completing first | Strict ordering requirement; the two cannot be done simultaneously |

---

## Sources

- Direct codebase inspection: `Cargo.toml`, `build.rs`, `src/lib.rs`, `src/main.rs`, `src/bin/cli/main.rs`, `labs/topology.clab.yml`, `labs/README.md`, `.gitignore` — all read at investigation time (2026-03-28)
- `dtolnay/rust-toolchain` GitHub action — HIGH confidence; widely used in rust-lang/cargo CI
- `Swatinem/rust-cache@v2` GitHub action — HIGH confidence; caches cargo registry and target directory including OUT_DIR
- `softprops/action-gh-release@v1` — MEDIUM confidence; most common pattern for GitHub release asset upload; alternatives (goreleaser) would be overkill for a single binary
- GitHub Actions workflow trigger documentation — verified YAML schema for `push: tags: ['v*']` and `pull_request` triggers
- Containerlab documentation — `kind: linux` bind-mount pattern confirmed against existing `topology.clab.yml`
- Keep a Changelog format — https://keepachangelog.com/en/1.0.0/
- SPDX dual-license expression: `MIT OR Apache-2.0` — standard Rust ecosystem convention (cargo, tokio, serde all use this)

---

*Architecture research for: GitHub publishing readiness — OpenRouter v3.0*
*Researched: 2026-03-28*
