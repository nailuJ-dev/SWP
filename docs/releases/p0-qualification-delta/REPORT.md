# P0 qualification delta — version remains v0.9.0-rc.1-pre.2

## Scope and evidence
Original uploaded ZIP CRC checked; 384/384 manifest entries verified. The baseline has no .git history; GitHub connector repository search for `sovereign-world-platform user:nailuJ-dev` returned an empty result. No remote commit, branch, CI run or push was verified. The exact input archive digest is in baseline-archive.sha256. Prompt in docs/releases/RESTART_PROMPT_PRE_RC1_PRE2.md read; original version preserved.

Fresh baseline local diagnostics: 14/14 commands PASS, 61 Python contracts, 10 Node parser tests, Go race and vet across three modules, five local E2E scenarios, 44 required artifacts/62 structural invariants/19 Cargo manifests. Evidence in baseline-local/. This campaign was started before the delta; it is not a full post-delta rerun. After delta, all 67 Python contracts and structural verifier passed; shell syntax passed. No Go, Rust, JS, database migration or production runtime changes. Six new tests exercise actual subprocesses with synthetic diagnostics, not the real Rust API. No new scientific results.

## Finding and repair
The prior catalogue startup negative oracle accepted any nonzero result other than timeout 124, including unrelated failure. Reproduced the exact predicate against /bin/false in delta/baseline-false-positive.log. Added tests/contracts/test_startup_rejection.py (RED before helper existed, GREEN after implementation); tests/e2e/expect_startup_rejection.py checks exit 101 and exact expected stderr diagnostic for the default Rust panic strategy; it rejects a zero or other exit, signal, missing executable, timeout, stdout-only and unrelated failure. The catalogue E2E harness invokes it separately for incorrect pin and incorrect scope and prints logs. Expected diagnostics derived from the existing Rust Result::expect call and parse errors; actual Rust binary behavior is not executed. This is a test-oracle repair, not proof of tenant isolation or runtime security. No dependencies added.

## Requirements matrix
| Gate | State | Evidence / next action |
|---|---|---|
| core | BLOCKED | No Cargo/rustc/psql; run workspace locked build/test/fmt/clippy, migrations, memory/PostGIS parity and restart |
| research | BLOCKED overall | Local Go checks and E2E pass; real Rust catalogue and Docker not run |
| dependencies | BLOCKED | DNS inaccessible, npm offline cache miss ENOTCACHED; no RustSec or npm vulnerability audit, no license/MSRV review |
| locks | BLOCKED | Both Cargo.lock and web/package-lock.json absent; no invented resolution |
| browser | NOT RUN | Build/API/Playwright Chromium prerequisites not available |
| api_image | BLOCKED | Docker absent |
| aggregate | NOT RUN | No identifiable GitHub run or commit; technical_gates_passed=false, production_release_authorized=false |

## Security limitations
Static spot review of workflows, API startup/auth/catalogue and test harnesses; no exhaustive code audit or live runtime security validation. DB owner role, RLS, migration atomicity, memory/PostGIS parity, backup/restore, supply-chain and image/action pinning, independent key anchors, revocation, fork prevention, production scale and browser cryptographic verification remain open. Other negative assertions (including database/container checks) still need diagnostic-specific tests on actual infrastructure. Preserve all earlier scientific negative results; no deployment or promotion.

## Next slice (no version bump until real evidence)
1. Identify accessible repository and exact baseline commit; import via normal branch/PR, preserve existing history. Do not upload secrets or tenant data.
2. On trusted networked build host: generate Cargo.lock (`cargo generate-lockfile`) and frontend lockfile (`cd web && npm install --package-lock-only --ignore-scripts --no-audit --no-fund`); review actual resolved licenses, MSRV and vulnerabilities, commit reviewed locks. No automatic dependency upgrades.
3. Run all six release-qualification gates on one SHA; inspect every job log including the newly strengthened negative catalogue checks. Correct observed compilation, migrations, browser, image and security failures with tests. See docs/GITHUB_QUALIFICATION.md for commands. Keep aggregate gate fail-closed. No RC1 until all six succeed.
4. After P0: transactional tenant-scoped catalogue and independent scientific holdouts as specified by original prompt; do not jump to RC2 or scale before actual qualification.
