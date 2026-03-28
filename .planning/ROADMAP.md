# Roadmap: OpenRouter

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** - Phases 1-9 (shipped 2026-03-19)
- ✅ **v1.1 BGP Production Readiness** - Phases 10-12 (shipped 2026-03-20)
- ✅ **v2.0 Graceful Restart & Session Hardening** - Phases 13-16 (shipped 2026-03-22)
- ✅ **v2.1 IPv6 Unicast MP-BGP** - Phases 17-22 (shipped 2026-03-22)
- ✅ **v2.2 CLI & BFD** - Phases 23-25 (shipped prior)
- ✅ **v2.3 BGP Security & Path Diversity** - Phases 26-29 (shipped 2026-03-28)
- 🚧 **v3.0 GitHub Publishing Readiness** - Phases 30-33 (in progress)

## Phases

<details>
<summary>✅ v1.0 through v2.3 (Phases 1-29) - SHIPPED</summary>

Phases 1-29 complete. See MILESTONES.md for details.

</details>

### 🚧 v3.0 GitHub Publishing Readiness (In Progress)

**Milestone Goal:** Polish and package the project for public GitHub publishing. Someone landing on the repo immediately understands what it is, can try it, and sees that it is well-engineered.

- [x] **Phase 30: Repo Hygiene and Code Cleanup** - Remove committed binaries, fix gitignore, add licenses, and achieve zero clippy warnings with clean formatting (completed 2026-03-28)
- [x] **Phase 31: CI Pipeline** - Establish GitHub Actions CI with build, test, clippy -D warnings, and fmt check on every push and PR (completed 2026-03-28)
- [x] **Phase 32: Documentation and Metadata** - Write README, CHANGELOG, Cargo.toml metadata, and annotated example configs (completed 2026-03-28)
- [ ] **Phase 33: Release Packaging and Demo** - Tag-triggered release workflow with pre-built binary upload and one-command Containerlab demo topology

## Phase Details

### Phase 30: Repo Hygiene and Code Cleanup
**Goal**: The repository is clean, legally licensed, and passes strict static analysis — ready for a CI pipeline that enforces these standards on every push
**Depends on**: Phases 1-29 (v2.3 complete)
**Requirements**: HYGIENE-01, HYGIENE-02, HYGIENE-03, HYGIENE-04, QUALITY-01, QUALITY-02, QUALITY-03, QUALITY-04
**Success Criteria** (what must be TRUE):
  1. `git ls-files labs/` shows no ELF binary files tracked in git
  2. `.planning/` directory is absent from `git ls-files` output
  3. `cargo clippy --all-targets -- -D warnings` exits with code 0 and zero diagnostic output
  4. `cargo fmt --check` exits with code 0 (no formatting diff)
  5. Both `LICENSE-MIT` and `LICENSE-APACHE` files exist in the repo root
**Plans:** 3/3 plans complete
Plans:
- [x] 30-01-PLAN.md — Git hygiene, licenses, and secret sanitization
- [x] 30-02-PLAN.md — Code formatting and clippy lint fixes
- [x] 30-03-PLAN.md — Public API visibility reduction

### Phase 31: CI Pipeline
**Goal**: Every push and PR triggers an automated Linux CI run that enforces build success, all tests passing, zero clippy warnings, and consistent formatting — a green badge is visible on the repo
**Depends on**: Phase 30
**Requirements**: CI-01, CI-02
**Success Criteria** (what must be TRUE):
  1. Pushing a commit to any branch triggers the CI workflow and a status badge appears in the README
  2. CI run completes successfully: build, `cargo test --all`, `cargo clippy -- -D warnings`, and `cargo fmt --check` all pass on `ubuntu-latest`
  3. A commit that introduces a clippy warning causes CI to fail with a non-zero exit code
  4. CI installs `protoc` before any cargo invocation so the tonic build script succeeds on a fresh runner
**Plans:** 1/1 plans complete
Plans:
- [x] 31-01-PLAN.md — GitHub Actions CI workflow and README badge

### Phase 32: Documentation and Metadata
**Goal**: A visitor to the repo can immediately understand what OpenRouter is, see its RFC compliance, follow a getting-started guide, and find example configurations — and Cargo.toml contains all fields needed for `cargo install --git`
**Depends on**: Phase 31
**Requirements**: DOCS-01, DOCS-02, DOCS-03, DOCS-04, PKG-01, PKG-02, PKG-03
**Success Criteria** (what must be TRUE):
  1. README renders a feature matrix and RFC compliance table listing all supported RFCs
  2. README contains an architecture overview describing the major components (FSM, RIB pipeline, policy engine, FIB, gRPC, CLI)
  3. A reader can follow the getting-started section to build and run OpenRouter against an example config without consulting any other file
  4. CHANGELOG.md lists all six shipped versions (v1.0 through v2.3) with key features per release
  5. `examples/` directory contains at least three commented TOML configs (basic eBGP, iBGP with route reflector, security-hardened)
**Plans:** 2/2 plans complete
Plans:
- [x] 32-01-PLAN.md — README expansion and CHANGELOG creation
- [x] 32-02-PLAN.md — Cargo.toml metadata and example configs

### Phase 33: Release Packaging and Demo
**Goal**: A tagged release produces downloadable pre-built Linux binaries automatically, and a first-time user can bring up a live BGP session with FRR using a single script
**Depends on**: Phase 32
**Requirements**: CI-03, PKG-04
**Success Criteria** (what must be TRUE):
  1. Pushing a `vX.Y.Z` git tag triggers the release workflow and attaches a pre-built `x86_64-unknown-linux-gnu` binary to the GitHub Release
  2. The demo topology script (`labs/demo/run-demo.sh`) brings up an FRR peer, establishes a BGP session, and prints received routes — completing without manual intervention
  3. `cargo install --git https://github.com/... openrouter` completes successfully using the metadata in Cargo.toml
**Plans**: TBD

## Progress

**Execution Order:** 30 → 31 → 32 → 33

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 30. Repo Hygiene and Code Cleanup | v3.0 | 3/3 | Complete    | 2026-03-28 |
| 31. CI Pipeline | v3.0 | 1/1 | Complete    | 2026-03-28 |
| 32. Documentation and Metadata | v3.0 | 2/2 | Complete   | 2026-03-28 |
| 33. Release Packaging and Demo | v3.0 | 0/TBD | Not started | - |
