# Project Research Summary

**Project:** OpenRouter v3.0 — GitHub Publishing Readiness
**Domain:** CI/CD, binary releases, documentation, and repo hygiene for an existing Rust BGP router
**Researched:** 2026-03-28
**Confidence:** HIGH

## Executive Summary

OpenRouter is a complete, battle-tested BGP-4 router implementation (27,500 LOC, 734 tests, 6 shipped milestones) that needs publication polish, not new protocol features. The v3.0 milestone is categorically a packaging and presentation problem, not a software development problem. The recommended approach is a strictly ordered sequence: fix repo hygiene first (remove committed binaries and untrack planning artifacts), establish CI second (Linux-only, with protoc install and Swatinem caching from day one), then write documentation and examples against a working CI baseline, and finally package a tagged binary release. Each phase depends on the previous one in ways that make reordering painful.

The key stack decisions are fully settled: `dtolnay/rust-toolchain@stable` over the abandoned `actions-rs` suite, `Swatinem/rust-cache@v2` for dependency caching (mandatory — cold builds take 8-15 minutes), `taiki-e/upload-rust-binary-action` for release binaries, and Linux-only CI targets throughout. No new Rust dependencies are added. Cargo.toml needs metadata fields (description, license, keywords, categories, repository, readme) and a release profile with `strip = true` to reduce binary size from ~40-80 MB to ~8-12 MB.

The primary risk is ordering violations: adding `cargo clippy -D warnings` to CI before fixing existing warnings causes an immediately broken CI badge, which is worse than no CI. Similarly, committed binaries (`labs/openrouter-binary`, `labs/openrouter-cli-binary`) and 281 tracked planning files must be removed before the repo goes public — git history is immutable and binary blobs cannot be cleanly patched after public exposure. The project's Containerlab multi-vendor interop (FRR + BIRD) is a genuine differentiator versus comparable Rust BGP projects (RustyBGP, bgpd-rs) and should be featured prominently in the README rather than buried in the labs directory.

## Key Findings

### Recommended Stack

No new Rust crate dependencies are introduced in v3.0. The tooling additions are entirely in the CI/CD layer: GitHub Actions workflow files, Cargo.toml metadata fields, and repo-level hygiene files. The core pattern is three separate workflow files — `ci.yml` (push/PR), `release.yml` (version tags), and `audit.yml` (weekly schedule) — which keeps CI and release concerns cleanly separated and independently debuggable.

**Core technologies:**
- `dtolnay/rust-toolchain@stable`: Rust toolchain install in CI — replaces the abandoned `actions-rs/toolchain`; maintained by core Rust team
- `Swatinem/rust-cache@v2`: Cargo dependency caching — mandatory for a project this size; reduces CI from 10-15 min cold to under 2 min warm
- `taiki-e/upload-rust-binary-action@v1`: GitHub Release binary upload — simpler than cargo-dist for a binary daemon not publishing to crates.io
- `arduino/setup-protoc@v3`: protoc installation in CI — required by `build.rs` which calls `tonic_prost_build`; `ubuntu-latest` does not pre-install it
- `cargo clippy --all-targets -- -D warnings`: Enforced static analysis — exit code is 0 without `-D warnings`; the flag is mandatory for enforcement
- `cargo fmt --all -- --check`: Format enforcement — requires a prior normalization commit to avoid a large formatting diff breaking CI on day one

**Critical version notes:**
- Target `x86_64-unknown-linux-gnu` only — the project uses `rtnetlink`, `netlink-packet-route`, and `libc::TCP_MD5SIG` which are Linux-only; macOS/Windows targets fail at compile time
- `[profile.release] strip = true` requires Rust 1.59+; set `rust-version = "1.75"` in Cargo.toml as a safe MSRV

See: [STACK.md](STACK.md)

### Expected Features

The v3.0 feature set is publication artifacts, not protocol features. Research cross-referenced against RustyBGP and bgpd-rs to establish baseline expectations for a serious open-source Rust networking project.

**Must have (table stakes — v3.0 launch):**
- README.md with architecture overview, feature/RFC matrix, and getting-started guide — first thing every visitor sees; absence causes immediate bounce
- LICENSE files (MIT OR Apache-2.0 dual) — legally required for contributors; without it the project is "all rights reserved" by default
- GitHub Actions CI (build + test + clippy + fmt, Linux-only) — CI badge is the primary trust signal; a red or missing badge signals an abandoned project
- Cargo.toml metadata fields (description, license, repository, keywords, categories, readme) — required for `cargo publish --dry-run`; enables `cargo install --git`
- `.gitignore` fixes — remove committed binaries from tracking before repo goes public; cannot be fixed cheaply after public exposure
- Code cleanup sufficient for `clippy -D warnings` to pass — CI cannot be green without this baseline
- CHANGELOG.md consolidated from 6 milestones — unique among Rust BGP projects; demonstrates project evolution to hiring managers

**Should have (differentiators — v3.x):**
- GitHub Releases binary (x86_64-linux, tagged release workflow) — lowers barrier to try the project; no compile-from-source required
- Architecture diagram in README (ASCII or Mermaid) — demonstrates design thinking; networking employers assess system architecture skill
- RFC compliance table in README — explicit RFC numbers, versions shipped, interop tested; neither RustyBGP nor bgpd-rs does this at this level
- Example configs (basic eBGP, iBGP with RR, dual-stack, security-hardened) — immediately usable reference configurations
- SECURITY.md — standard for network infrastructure projects

**Defer (v4+):**
- Publish to crates.io — a BGP router daemon is not a library; creates ongoing maintenance burden without proportional benefit
- Docker image — Containerlab already handles network isolation; a Docker image without Containerlab context is useless for BGP testing
- Code coverage (tarpaulin/llvm-cov) — adds 2-3x CI time; line coverage is a poor metric for a protocol implementation
- Dependabot — creates merge noise without a real review process; `cargo audit` on weekly schedule covers security-relevant updates

See: [FEATURES.md](FEATURES.md)

### Architecture Approach

The v3.0 architecture is a set of publishing artifacts that attach to the existing codebase without modifying any BGP protocol logic. The deliverables decompose into four independent quadrants: CI pipeline (`.github/workflows/`), release packaging (Cargo.toml + release.yml), documentation and examples (README, CHANGELOG, `examples/`), and code hygiene (in-place changes to `src/` with no structural changes). These quadrants have a defined build order driven by dependency constraints, not arbitrary preference.

**Major components and their deliverables:**
1. **Repo Hygiene** — `.gitignore` fixes, `git rm --cached` for committed binaries, `.planning/` untracking, credential placeholder in auth config, `cargo fmt --all` normalization commit
2. **CI Pipeline** — `.github/workflows/ci.yml` (push/PR: fmt-check, clippy -D warnings, cargo test), `.github/workflows/audit.yml` (weekly: cargo-deny for CVE + license checks)
3. **Documentation Layer** — `README.md` (feature matrix, two getting-started paths, architecture diagram, Containerlab section), `CHANGELOG.md` (Keep a Changelog format, 6 milestones), `LICENSE`, `examples/` (4 TOML configs), `rust-toolchain.toml`
4. **Release Packaging** — `.github/workflows/release.yml` (tag-triggered: gnu + musl binary upload via `taiki-e/upload-rust-binary-action`), Cargo.toml version bump to 1.0.0, `[profile.release]` strip config

See: [ARCHITECTURE.md](ARCHITECTURE.md)

### Critical Pitfalls

1. **Compiled binaries committed to git** — `labs/openrouter-binary` (9 MB ELF) is currently tracked. Must run `git rm --cached` before repo goes public; git history is immutable and recovery after public exposure requires a destructive force-push with `git filter-repo`.

2. **CI fails on first run due to missing `protoc`** — `build.rs` calls `tonic_prost_build` which requires `protoc`; `ubuntu-latest` runners do not pre-install it. Add `arduino/setup-protoc@v3` step before any `cargo` command or CI will never achieve a green first run.

3. **Adding `clippy -D warnings` before fixing existing warnings** — causes immediate CI failure on day one. Code cleanup must complete before CI is written; these two steps cannot be swapped or overlapped.

4. **CI matrix includes macOS or Windows targets** — the project uses `rtnetlink`, `netlink-packet-route`, and `libc::TCP_MD5SIG` which do not compile on non-Linux. A matrix with macOS/Windows produces red badges on first run; a red badge is worse than no badge.

5. **281 `.planning/` files tracked in git** — all planning artifacts will become public when the repo is published. Untrack with `git rm -r --cached .planning/` and add to `.gitignore` before going public.

6. **`cargo fmt --check` fails on first CI run** — 27,500 LOC developed without enforced formatting likely has inconsistencies. Run `cargo fmt --all` as an isolated normalization commit before adding the CI check; add the commit SHA to `.git-blame-ignore-revs`.

7. **Hardcoded password in tracked config** — `labs/openrouter-auth.toml` contains `password = "secretpassword"` three times; replace with documented placeholder before repo goes public.

See: [PITFALLS.md](PITFALLS.md)

---

## Implications for Roadmap

The architecture research identifies a strict build order driven by hard dependency constraints. This is not arbitrary — each phase gates the next in specific, concrete ways.

### Phase 1: Repo Hygiene and Code Cleanup

**Rationale:** This phase must come first because its outputs are prerequisites for every other phase. Committed binaries cannot be gitignored away — they require `git rm --cached`. The planning directory untracking must happen before the repo is public. The `cargo fmt` normalization commit must precede the CI fmt-check. All existing clippy warnings must be resolved before CI adds `-D warnings`. These are all blocking dependencies with no workaround.

**Delivers:**
- Committed binaries removed from git tracking (`git rm --cached labs/openrouter-binary labs/openrouter-cli-binary`)
- `.planning/` untracked (`git rm -r --cached .planning/`)
- `.gitignore` updated with all exclusions (`target/`, `labs/*-binary`, `.planning/`)
- `labs/openrouter-auth.toml` password replaced with documented placeholder
- `cargo fmt --all` normalization commit (isolated, added to `.git-blame-ignore-revs`)
- All clippy warnings resolved so `cargo clippy --all-targets -- -D warnings` exits 0

**Addresses:** Table-stakes features (gitignore, code cleanup)
**Avoids:** Binary-in-git pitfall, clippy-before-cleanup pitfall, planning-artifacts-exposed pitfall, hardcoded-credential pitfall

### Phase 2: CI Pipeline

**Rationale:** CI must be established before documentation and examples are written. Any content added after CI exists is automatically validated on the next push. The protoc install step must be in the workflow from day one or the first CI run fails. This phase cannot come before Phase 1 because `clippy -D warnings` would immediately break CI on uncommitted warnings.

**Delivers:**
- `.github/workflows/ci.yml` — Linux-only, protoc install, fmt-check, clippy -D warnings, cargo test --all
- `Swatinem/rust-cache@v2` configured (warm CI under 2 minutes)
- `.github/workflows/audit.yml` — weekly cargo-deny for CVE and license compliance
- Green CI badge on first run
- `rust-toolchain.toml` at repo root

**Uses:** `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`, `arduino/setup-protoc@v3`
**Avoids:** macOS/Windows matrix pitfall, missing protoc pitfall, slow-CI-without-cache pitfall, clippy-without-D-warnings pitfall

### Phase 3: Documentation and Examples

**Rationale:** README is the synthesis document — it references CI badges (Phase 2), example configs, and the demo topology. Writing it when all referenced artifacts exist produces a more accurate document. CHANGELOG consolidates 6 milestones of history and benefits from CI existing so the repo is in a verified state when the README is drafted. Cargo.toml metadata (description, license, repository, keywords) is added in this phase as it is documentation-facing.

**Delivers:**
- `README.md` — project description, Linux-only callout, two getting-started paths (cargo test path and Containerlab path), RFC/feature matrix, architecture diagram, badge row (CI status + license)
- `CHANGELOG.md` — consolidated from `.planning/milestones/` in Keep a Changelog format, one entry per shipped version (v1.0 through v2.3)
- `LICENSE-MIT` and `LICENSE-APACHE` dual-license files
- `examples/` directory — 4 commented TOML configs: basic-ebgp, route-reflector, dual-stack, security-hardened
- Cargo.toml metadata additions (description, license, repository, keywords, categories, readme, rust-version)
- `[profile.release]` block (opt-level 3, lto, codegen-units 1, strip true)

**Addresses:** README (P1), LICENSE (P1), CHANGELOG (P1), example configs (P2), Cargo.toml metadata (P1), architecture diagram (P2), RFC compliance table (differentiator)
**Avoids:** README-assumes-lab-prerequisites pitfall, missing-license pitfall, missing-Cargo-metadata pitfall

### Phase 4: Release Packaging and Demo

**Rationale:** Release workflow requires a working CI baseline (Phase 2) and complete Cargo.toml metadata (Phase 3). The version bump to 1.0.0 is the release trigger. The demo topology (`labs/demo/`) is architecturally independent but is best created after the README exists, since the README documents where the demo fits in the getting-started flow.

**Delivers:**
- `.github/workflows/release.yml` — tag-triggered, builds `x86_64-unknown-linux-gnu` and `x86_64-unknown-linux-musl` binaries, uploads via `taiki-e/upload-rust-binary-action@v1`
- `labs/demo/` — minimal 1-FRR-peer eBGP topology with `run-demo.sh` that builds from source, deploys, and verifies
- Cargo.toml version bumped to 1.0.0
- First tagged release (`v1.0.0`) with pre-built binary artifacts
- SECURITY.md vulnerability reporting policy

**Uses:** `taiki-e/upload-rust-binary-action@v1`
**Addresses:** GitHub Releases binary (P2), demo topology (P2), SECURITY.md (P2)

### Phase Ordering Rationale

- Phase 1 before Phase 2: `cargo clippy -D warnings` in CI fails immediately if warnings exist; `cargo fmt --check` in CI fails if code was never normalized; binary removal from git cannot be deferred
- Phase 2 before Phase 3: CI badge in README would be red or missing if CI does not exist when README is written; CI validates all content added in Phase 3
- Phase 3 before Phase 4: Release workflow requires complete Cargo.toml metadata; README must document the release download path before the release exists; CHANGELOG informs the release notes
- Phase 4 is the capstone: tags the first public release; all prior phases must be clean and green

### Research Flags

None of the v3.0 phases require additional research via `/gsd:research-phase`. The domain (GitHub publishing readiness for a Rust binary project) is well-documented and the research is HIGH confidence throughout.

Phases with standard patterns (skip research-phase):
- **Phase 1 (Repo Hygiene):** Standard git operations (`git rm --cached`, `.gitignore`) and cargo commands (`cargo fmt --all`, `cargo clippy`). No unknowns.
- **Phase 2 (CI Pipeline):** GitHub Actions YAML patterns are fully specified in STACK.md with working examples. Action versions confirmed. Protoc install step is known. No unknowns.
- **Phase 3 (Documentation):** Content writing task. RFC matrix data exists in `.planning/` artifacts. Cargo.toml fields are specified. No technical unknowns; effort is authoring time.
- **Phase 4 (Release):** `taiki-e/upload-rust-binary-action@v1` usage is specified. musl build requires `apt-get install musl-tools` step. No unknowns.

---

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | All GitHub Actions versions confirmed against current releases. Cargo.toml field requirements verified against official Cargo Book. `actions-rs` abandonment confirmed. Linux-only target confirmed from codebase inspection of `rtnetlink` and `libc::TCP_MD5SIG` usage. |
| Features | HIGH | Cross-referenced against RustyBGP and bgpd-rs for baseline calibration. Cargo.toml required fields verified against `cargo publish --dry-run` behavior. Anti-features justified with clear rationale (binary daemon vs. library, Linux-only constraints). |
| Architecture | HIGH | Based on direct codebase inspection (Cargo.toml, build.rs, src/lib.rs, labs/ structure). Component boundaries and build order derived from actual dependency constraints, not speculation. ARCHITECTURE.md notes which files are new vs. modified. |
| Pitfalls | HIGH | All pitfalls verified against actual repo state via `git ls-files`. Committed binaries confirmed present. `.planning/` tracking confirmed (281 files). Hardcoded password confirmed in auth config. CI failure modes (protoc, Linux-only) confirmed from Tonic/rtnetlink documentation. |

**Overall confidence:** HIGH

### Gaps to Address

- **Cargo.toml version number:** STACK.md says bump to `3.0.0`; ARCHITECTURE.md says bump to `1.0.0`. This is a project decision, not a research gap. Recommendation: use `1.0.0` since this is the first public release; the v3.0 milestone label is an internal milestone counter.
- **`softprops/action-gh-release` vs. `taiki-e/upload-rust-binary-action`:** ARCHITECTURE.md uses `softprops/action-gh-release` in workflow examples while STACK.md recommends `taiki-e/upload-rust-binary-action`. Either works; `taiki-e/upload-rust-binary-action` is the cleaner choice as it handles tarball creation automatically.
- **musl build feasibility:** musl is listed as a secondary release target but has not been tested locally. Low risk — if the musl build fails in CI due to an incompatible transitive dependency, drop it from the release matrix and ship gnu only.
- **Actual clippy warning count:** Research confirms warnings likely exist (27,500 LOC developed without enforced `-D warnings`) but did not audit them. Phase 1 should start with `cargo clippy --all-targets -- -D warnings` to assess cleanup scope before estimating effort.

## Sources

### Primary (HIGH confidence)
- Direct codebase inspection — `git ls-files`, `Cargo.toml`, `build.rs`, `src/lib.rs`, `labs/openrouter-auth.toml`, `.gitignore`, `labs/topology.clab.yml` — all read at research time (2026-03-28)
- [Cargo — The Manifest Format](https://doc.rust-lang.org/cargo/reference/manifest.html) — metadata field requirements, SPDX license format, category slugs
- [Cargo — Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html) — required fields, `cargo publish --dry-run` behavior
- [dtolnay/rust-toolchain README](https://github.com/dtolnay/rust-toolchain/blob/master/README.md) — inputs, stable channel behavior
- [Swatinem/rust-cache README](https://github.com/Swatinem/rust-cache/blob/master/README.md) — v2 current, cache key strategy, 10 GB limit
- [taiki-e/upload-rust-binary-action](https://github.com/taiki-e/upload-rust-binary-action) — supported targets, configuration options
- [rust-netlink/rtnetlink](https://github.com/rust-netlink/rtnetlink) — Linux-only nature confirmed
- [GitHub Docs — Removing sensitive data](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository) — `git filter-repo` approach, cost of history rewrite after public exposure

### Secondary (MEDIUM confidence)
- [LukeMathWalker Rust CI gist](https://gist.github.com/LukeMathWalker/5ae1107432ce283310c3e601fac915f3) — modern CI pattern without actions-rs; widely referenced in Rust community
- [arduino/setup-protoc](https://github.com/arduino/setup-protoc) — standard protoc install for Tonic/prost projects in CI
- [RustyBGP GitHub](https://github.com/osrg/rustybgp) — competitor reference for README structure and feature presentation
- [bgpd-rs GitHub](https://github.com/thepacketgeek/bgpd-rs) — competitor reference for README and config examples
- [shift.click — GitHub Actions for Rust](https://shift.click/blog/github-actions-rust/) — clippy `-D warnings`, fmt check, matrix guidance
- [Depot — Fast Rust Builds](https://depot.dev/blog/sccache-in-github-actions) — cache limits, `Swatinem/rust-cache` vs. raw `actions/cache` comparison

---
*Research completed: 2026-03-28*
*Ready for roadmap: yes*
