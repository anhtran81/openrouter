# Phase 30: Repo Hygiene and Code Cleanup - Research

**Researched:** 2026-03-28
**Domain:** Rust project hygiene — git tracking, license, clippy, rustfmt, dead code, visibility
**Confidence:** HIGH (all findings from direct codebase inspection)

## Summary

Phase 30 is a pure hygiene and code quality pass before the repository goes public. All findings
below are from direct inspection of the current codebase — no uncertainty about what exists.

The four hygiene tasks are mechanical git operations: add `.gitignore` entries, run `git rm --cached`
on the tracked ELF binary and `.planning/` tree, add license files, and sanitize the auth config.
The four quality tasks require actual code changes: 85 clippy errors across ~15 files and ~2229
formatting diff hunks across many files. The formatting fix is one command (`cargo fmt`). The clippy
fixes range from trivial (remove unused imports, delete dead test helpers) to moderate (introduce a
config-struct for functions with >7 arguments).

**Primary recommendation:** Run `cargo fmt` first (zero risk, fixes formatting in one shot), then
address clippy errors file-by-file in order of severity. The `too-many-arguments` lints require
introducing a builder/config struct — plan these as separate tasks from the mechanical fixes.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
All implementation choices are at Claude's discretion — pure infrastructure phase. Use ROADMAP
phase goal, success criteria, and codebase conventions to guide decisions.

### Claude's Discretion
All implementation choices.

### Deferred Ideas (OUT OF SCOPE)
None — discuss phase skipped.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| HYGIENE-01 | `.gitignore` covers build artifacts, binaries, `.planning/`, and editor files | Current `.gitignore` lacks `labs/openrouter-binary`, `labs/openrouter-cli-binary`, and `.planning/`; needs three entries |
| HYGIENE-02 | Committed binaries (`labs/openrouter-binary`, `labs/openrouter-cli-binary`) removed from git tracking | `labs/openrouter-binary` is tracked as ELF; `labs/openrouter-cli-binary` is untracked. Only the former needs `git rm --cached` |
| HYGIENE-03 | `.planning/` directory excluded from published repo via `.gitignore` | 284 files under `.planning/` are currently tracked; `git rm -r --cached .planning/` removes all from index |
| HYGIENE-04 | Dual MIT/Apache-2.0 license files present in repo root | Neither `LICENSE-MIT` nor `LICENSE-APACHE` exists in the repo root; both must be created |
| QUALITY-01 | Zero clippy warnings with `cargo clippy --all-targets -- -D warnings` | 85 errors currently; categorized below |
| QUALITY-02 | All code formatted with `cargo fmt` — no diff on `cargo fmt --check` | 2229 diff hunks across many files; `cargo fmt` fixes all in one command |
| QUALITY-03 | Dead code removed — no unused functions, imports, or types | Dead code is a subset of the 85 clippy errors; covered by QUALITY-01 fix |
| QUALITY-04 | Public API surface minimized — only items needed for binary entry points are `pub` | 145 pub non-module declarations; many internal items should be `pub(crate)` |
</phase_requirements>

## Standard Stack

### Core
| Tool | Version | Purpose | Why Standard |
|------|---------|---------|--------------|
| cargo clippy | bundled with rustc | Lint enforcement | Rust official linter; `-D warnings` is the CI-grade flag |
| cargo fmt | bundled with rustc | Formatting enforcement | Rust official formatter; `--check` is the CI gate pattern |
| git rm --cached | git built-in | Remove file from index without deleting from disk | Only way to untrack a file while preserving it locally |

### Supporting
| Tool | Version | Purpose | When to Use |
|------|---------|---------|-------------|
| rustfmt.toml | n/a (config) | Tune formatting style | Only if defaults conflict with existing style; prefer defaults |

**Note:** No external crates are needed for this phase. All tools are already available in the project toolchain.

**Version verification:** Confirmed cargo is available at `~/.cargo/bin/cargo`. Clippy output shows
`rust-1.94.0` in help URLs — this is the active toolchain version.

## Architecture Patterns

### Recommended Task Sequence
The tasks have a natural dependency order:
1. `cargo fmt` — zero-risk, one command, fixes QUALITY-02 completely
2. Remove unused imports — mechanical, each is one line deletion
3. Remove dead functions/fields — verify no call sites exist before deleting
4. Fix mechanical lints (div_ceil, is_multiple_of, bool_assert, etc.) — clippy suggestions are precise
5. Fix `too-many-arguments` lints — structural refactor, requires introducing a config struct
6. Add `Default` impls for RIB types — add `impl Default for X { fn default() -> Self { X::new() } }`
7. Fix visibility (`pub` -> `pub(crate)`) — after clippy is clean, audit pub items

### Git Hygiene Pattern
```
# Step 1: Add entries to .gitignore
echo 'labs/openrouter-binary' >> .gitignore
echo 'labs/openrouter-cli-binary' >> .gitignore
echo '.planning/' >> .gitignore

# Step 2: Remove tracked files from index (does NOT delete files from disk)
git rm --cached labs/openrouter-binary
git rm -r --cached .planning/

# Step 3: Verify
git ls-files labs/ | grep -E 'binary'   # should be empty
git ls-files | grep '\.planning/'        # should be empty
```

### License Pattern (MIT + Apache-2.0 dual license)
The Rust ecosystem standard is dual MIT/Apache-2.0 licensing. Both files live in the repo root.
Cargo.toml should declare `license = "MIT OR Apache-2.0"`.

The canonical text sources:
- MIT: https://opensource.org/licenses/MIT
- Apache-2.0: https://www.apache.org/licenses/LICENSE-2.0.txt

Each file should have the copyright line: `Copyright (c) 2024-2026 [Author Name]`.

### Clippy Fix Patterns

**Unused imports** (13 occurrences across 6 files):
```rust
// BEFORE
use crate::bgp::update::{ParsedUpdate, encode_update, encode_update_add_path, encode_attribute_pub, reconstruct_as4_path};

// AFTER — remove the specific unused item
use crate::bgp::update::{ParsedUpdate, encode_update, encode_update_add_path, reconstruct_as4_path};
```

**div_ceil replacement** (13 occurrences — the largest single category):
```rust
// BEFORE (manual reimplementation)
(n + d - 1) / d

// AFTER
n.div_ceil(d)
```
Note: `div_ceil` is stable since Rust 1.73 for integers.

**is_multiple_of replacement** (6 occurrences):
```rust
// BEFORE
n % d == 0

// AFTER
n.is_multiple_of(d)
```
Note: `is_multiple_of` is stable since Rust 1.86 — confirm toolchain version supports this.

**Default implementation for RIB types** (8 structs: AdjRibIn, AdjRibInV6, AdjRibOut, AdjRibOutV6, LocRib, LocRibV6, PathIdAllocator, VrpTable):
```rust
// Pattern: add after existing impl block
impl Default for AdjRibIn {
    fn default() -> Self {
        Self::new()
    }
}
```

**Dead code removal** (functions/fields never used):
- `BfdManager::ttl_validation_enabled` (field)
- `BfdManager::compute_next_timer` (method)
- `rib/manager.rs` test helpers: `prefix_v6_b`, `make_route_with_otc`, `make_route_without_otc`
- These are in test modules — verify with `#[cfg(test)]` scope before deleting

**too-many-arguments** (3 locations: `Fsm::new`, `execute_actions`, `peer_session_task`):
```rust
// BEFORE: 10-argument function
pub fn new(
    local_as: u32,
    local_bgp_id: Ipv4Addr,
    configured_hold_time: Duration,
    peer_addr: SocketAddr,
    is_restarting: bool,
    advertise_ipv6: bool,
    bgp_role: Option<BgpRole>,
    strict_mode: bool,
    add_path_send: bool,
    add_path_receive: bool,
) -> Self

// AFTER: introduce a config struct
pub struct FsmConfig {
    pub local_as: u32,
    pub local_bgp_id: Ipv4Addr,
    pub configured_hold_time: Duration,
    pub peer_addr: SocketAddr,
    pub is_restarting: bool,
    pub advertise_ipv6: bool,
    pub bgp_role: Option<BgpRole>,
    pub strict_mode: bool,
    pub add_path_send: bool,
    pub add_path_receive: bool,
}

pub fn new(config: FsmConfig) -> Self
```
This change requires updating all call sites of `Fsm::new`. Locate them with:
`grep -rn "Fsm::new(" src/`

**bool_assert_comparison** (1 occurrence in config/types.rs):
```rust
// BEFORE
assert_eq!(config2.peers[0].enable_ipv6, true);
// AFTER
assert!(config2.peers[0].enable_ipv6);
```

**useless_vec in tests** (2 occurrences in bgp/fsm.rs):
```rust
// BEFORE
let caps = vec![Capability::..., Capability::...];
// AFTER
let caps = [Capability::..., Capability::...];
```

### Visibility Reduction Pattern
After clippy is clean, audit public items that are only consumed by the two binaries:
```bash
# Find pub items that have no external consumers (used only in src/ by the bins)
grep -rn "^pub fn\|^pub struct\|^pub enum" src/ --include="*.rs"
```
Strategy: change `pub` to `pub(crate)` for any item not in the gRPC proto-generated API surface.
The modules `tcp_md5` and `gtsm` are already `pub(crate)` in `lib.rs` — use this as the model.

### Anti-Patterns to Avoid
- **Suppressing warnings with `#[allow(...)]`:** Do NOT add allow attributes to pass QUALITY-01. Fix the underlying issue.
- **Deleting dead code that is actually used in integration tests:** Check `tests/session_isolation.rs` before deleting any `pub` function suspected to be unused.
- **Force-pushing to remove git history of binary:** The success criterion only requires `git ls-files labs/` shows no ELF binary. `git rm --cached` satisfies this without history rewrite.
- **Leaving `password = "secretpassword"` in labs/openrouter-auth.toml:** STATE.md flags this as a blocker before public release. Replace with placeholder `password = "CHANGEME"`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Formatting | Custom formatting scripts | `cargo fmt` | Rustfmt is the standard; custom scripts diverge |
| Lint enforcement | Manual code review checklist | `cargo clippy -- -D warnings` | Clippy knows all lint rules precisely |
| License text | Writing license text from scratch | Copy from opensource.org / apache.org | Exact legal text matters; custom wording is not a valid open source license |
| Removing file from git | `git filter-branch` or `git rebase` | `git rm --cached` | History rewrite is irreversible and unnecessary for this goal |

## Common Pitfalls

### Pitfall 1: `is_multiple_of` may not be stable in the project toolchain
**What goes wrong:** `is_multiple_of` was stabilized in Rust 1.86.0. If the project toolchain is
older than 1.86, clippy will suggest it but `cargo build` will fail when the code uses it.
**Why it happens:** Clippy knows about nightly/stable features but the compiler enforces the MSRV.
**How to avoid:** Run `rustc --version` to confirm toolchain version. If below 1.86, use
`n % d == 0` pattern or add `rust-version = "1.86"` to Cargo.toml.
**Warning signs:** `error[E0599]: no method named 'is_multiple_of'` after applying the fix.

### Pitfall 2: `.planning/` removal leaves a large commit diff
**What goes wrong:** `git rm -r --cached .planning/` stages 284 file deletions. This is a large
commit that makes `git log --stat` noisy.
**Why it happens:** Many files accumulated over the milestone history.
**How to avoid:** Accept the large commit — it's correct. Alternatively, use a single squashed
commit message like `chore: untrack .planning/ from git (284 files, now gitignored)`.

### Pitfall 3: `too-many-arguments` refactor breaks call sites
**What goes wrong:** Introducing `FsmConfig`/`SessionConfig` struct changes every call site. If any
call site is missed, the code will fail to compile.
**Why it happens:** The refactor is structural, not mechanical.
**How to avoid:** After renaming the function signature, let the compiler find all call sites via
`cargo build` errors. Fix each one before proceeding.
**Warning signs:** `error[E0061]: this function takes 1 argument but N arguments were supplied`.

### Pitfall 4: Dead code that is actually tested
**What goes wrong:** `make_route_with_otc`, `make_route_without_otc`, and `prefix_v6_b` appear
unused but may be test helper functions that are conditionally compiled.
**Why it happens:** Clippy's dead-code detection does not always see test-only code paths clearly.
**How to avoid:** Before deleting any function flagged as dead code, confirm it has no `#[test]`
module call sites with `grep -n "function_name" src/`.

### Pitfall 5: `cargo fmt` changes interfere with ongoing clippy fixes
**What goes wrong:** If clippy fixes and formatting are interleaved, each `cargo fmt --check` run
will show formatting diffs from the partially-fixed code.
**Why it happens:** Mixing structural changes with formatting.
**How to avoid:** Run `cargo fmt` once at the start. All subsequent changes will be formatted
correctly if the developer runs `cargo fmt` again at end of each edit session.

## Code Examples

### Verified: Removing tracked files from git index
```bash
# Source: git documentation / direct verification
# Remove tracked ELF binary from index (file stays on disk)
git rm --cached labs/openrouter-binary

# Remove all tracked .planning/ files from index (files stay on disk)
git rm -r --cached .planning/

# Verify
git ls-files labs/ | xargs file 2>/dev/null | grep ELF  # must be empty
git ls-files | grep '\.planning/'                        # must be empty
```

### Verified: .gitignore entries to add
```gitignore
# Binaries (built outputs committed to labs/)
labs/openrouter-binary
labs/openrouter-cli-binary

# Planning documents (internal tooling, not for public consumption)
.planning/
```

### Verified: MIT license file header
```
MIT License

Copyright (c) 2024-2026 [Author Name]

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Verified: Apache-2.0 license file
The full Apache-2.0 license text is 202 lines. Source:
https://www.apache.org/licenses/LICENSE-2.0.txt
The file should be named `LICENSE-APACHE` at the repo root. The copyright notice goes in a
separate `NOTICE` file if desired, but is not required by Apache-2.0.

### Verified: Cargo.toml license field
```toml
# Source: Rust API guidelines + crates.io documentation
license = "MIT OR Apache-2.0"
```

### Verified: Clippy category breakdown (85 total errors)
| Category | Count | Fix Strategy |
|----------|-------|--------------|
| `manually reimplementing div_ceil` | 13 | Replace with `.div_ceil()` |
| `unused import` | 13 | Delete the import line or specific item |
| `new_without_default` | 8 | Add `impl Default for X { fn default() -> Self { X::new() } }` |
| `is_multiple_of` | 6 | Replace `n % d == 0` with `.is_multiple_of(d)` |
| `doc list item without indentation` | 5 | Add 3-space indent to doc list items |
| `dead_code` (field/method/fn) | 5 | Delete unused items after verifying no call sites |
| `too_many_arguments` | 3 | Introduce config struct |
| `bool_assert_comparison` | 1 | `assert_eq!(x, true)` -> `assert!(x)` |
| `useless_vec` | 2 | `vec![...]` -> `[...]` in tests |
| Other mechanical lints | ~29 | Each has a precise clippy suggestion to follow |

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| `(n + d - 1) / d` for div_ceil | `n.div_ceil(d)` | Rust 1.73 (stable) | clippy enforces this now |
| Manual `n % d == 0` | `n.is_multiple_of(d)` | Rust 1.86 (stable) | verify toolchain >= 1.86 |
| `pub` for all internal items | `pub(crate)` for internal API | Always best practice | reduces accidental leakage |

## Open Questions

1. **Toolchain version for `is_multiple_of`**
   - What we know: Clippy (rust-1.94.0 per help URLs) recommends `is_multiple_of`
   - What's unclear: Whether the installed `rustc` is actually 1.94 or if clippy is ahead of the compiler
   - Recommendation: Run `rustc --version` in the first plan task and verify before applying `is_multiple_of` fixes

2. **Author name for license files**
   - What we know: Neither LICENSE file exists yet; both must be created
   - What's unclear: Whether the license should use a personal name or organization name
   - Recommendation: Use the git config author name (`git config user.name`) as the default; planner can override

3. **Exact scope of QUALITY-04 (pub -> pub(crate))**
   - What we know: 145 `pub` items exist; many are consumed only by the two binaries
   - What's unclear: How aggressively to reduce visibility — minimizing could break test modules that import pub items
   - Recommendation: Focus on items where `pub(crate)` is unambiguously correct (items only used within the library crate, not called from `src/main.rs` or `src/bin/cli/`). Keep `pub` for gRPC service implementations that may be used externally.

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| cargo clippy | QUALITY-01 | Yes | rust-1.94.0 (inferred) | — |
| cargo fmt | QUALITY-02 | Yes | rust-1.94.0 (inferred) | — |
| git | HYGIENE-01/02/03 | Yes | system git | — |

All required tools are available. No missing dependencies.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test harness + tokio-test |
| Config file | none (no pytest.ini or jest.config) |
| Quick run command | `~/.cargo/bin/cargo test --lib 2>&1 \| tail -5` |
| Full suite command | `~/.cargo/bin/cargo test 2>&1 \| tail -10` |

### Phase Requirements -> Test Map
| Req ID | Behavior | Test Type | Automated Command | Verification |
|--------|----------|-----------|-------------------|--------------|
| HYGIENE-01 | .gitignore entries present | shell check | `git ls-files labs/ \| xargs file \| grep ELF` | Manual verify = empty |
| HYGIENE-02 | No ELF binary tracked | shell check | `git ls-files labs/ \| xargs file \| grep ELF` | Must be empty |
| HYGIENE-03 | .planning/ not tracked | shell check | `git ls-files \| grep '\.planning/'` | Must be empty |
| HYGIENE-04 | License files exist | shell check | `ls LICENSE-MIT LICENSE-APACHE` | Both must exist |
| QUALITY-01 | Zero clippy errors | automated | `~/.cargo/bin/cargo clippy --all-targets -- -D warnings` | Exit code 0 |
| QUALITY-02 | Zero format diff | automated | `~/.cargo/bin/cargo fmt --check` | Exit code 0 |
| QUALITY-03 | No dead code | automated | Covered by QUALITY-01 (dead_code is a clippy lint) | Exit code 0 |
| QUALITY-04 | pub surface minimal | manual review | `grep -rn "^pub " src/ --include="*.rs" \| grep -v "pub mod\|pub use\|pub(crate)"` | Count decreases |

### Sampling Rate
- **Per task commit:** `~/.cargo/bin/cargo clippy --all-targets -- -D warnings 2>&1 | tail -3`
- **Per wave merge:** `~/.cargo/bin/cargo test 2>&1 | tail -5`
- **Phase gate:** All 5 success criteria shell commands must pass before `/gsd:verify-work`

### Wave 0 Gaps
None — existing test infrastructure (738 test functions) covers the codebase. No new test files
needed for hygiene phase. The success criteria are validated by shell commands, not new tests.

## Sources

### Primary (HIGH confidence)
- Direct codebase inspection — `cargo clippy --all-targets -- -D warnings` output (85 errors, enumerated)
- Direct codebase inspection — `cargo fmt --check` output (2229 diff hunks)
- Direct codebase inspection — `git ls-files` output (284 .planning/ files tracked, `labs/openrouter-binary` tracked as ELF)
- Direct codebase inspection — `.gitignore` current state (missing binary and .planning/ entries)
- Direct codebase inspection — `labs/openrouter-auth.toml` (contains `password = "secretpassword"`)

### Secondary (MEDIUM confidence)
- Rust standard dual-licensing convention (MIT OR Apache-2.0) — widely documented in Rust API guidelines
- `div_ceil` stable since Rust 1.73 — rust-lang release notes
- `is_multiple_of` stable since Rust 1.86 — rust-lang release notes

### Tertiary (LOW confidence)
- None — all critical findings from direct inspection

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all tools confirmed available via direct invocation
- Architecture: HIGH — all patterns derived from actual clippy output, not hypothesis
- Pitfalls: HIGH — derived from specific error categories observed in this codebase

**Research date:** 2026-03-28
**Valid until:** 2026-04-28 (stable tooling; no external moving parts)
