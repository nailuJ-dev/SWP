# AGENTS.md — Canonical Agent Handoff

This file is authoritative for coding agents.

## Mission
Build a sovereign adaptive world-intelligence platform that turns geospatial, sensor and documentary data into a living bitemporal world model.

## Non-negotiable invariants
1. Production runtime is Rust-first.
2. Customer data egress is denied by default.
3. LLMs and agents do not execute arbitrary shell commands in production.
4. Natural-language/voice geo actions must compile to typed GeoDSL before execution.
5. Never use private chain-of-thought as a compliance artifact; record evidence, tools, inputs, outputs, policies and verifier results.
6. Critical decisions must be replayable and carry provenance.
7. Production and Research Lane credentials/networks/storage are separate.
8. Evolution candidates cannot self-promote.
9. Private graders are isolated from candidate generators.
10. Observed, estimated and predicted state are distinct.
11. Valid time and system/knowledge time are distinct.
12. All tenant-scoped repositories must enforce tenant isolation.

## Required workflow
Read specs → write failing test → implement minimum → targeted tests → workspace verification → docs/ADR updates.
Never claim a test/build was run unless it was actually run.

## v0.4 Agentic Geo invariants
- Geo intents are auditable only after canonical GeoDSL compilation.
- Map Agent tools are allowlisted and READ/ANALYZE-only in v0.4.
- Unknown verbs, tools, capabilities, and unresolved selected regions fail closed.
- Browser/cloud ASR is never silently enabled; speech providers must be explicitly approved by deployment policy.

## v0.5 Assurance invariants
- Every auditable production decision uses an immutable DecisionEnvelope; duplicate IDs are rejected.
- A DecisionEnvelope digest is verified on durable read/write.
- ReasoningRecord is evidence/tool/policy/verifier based; never persist private reasoning traces.
- Policy files are versioned and malformed policy fails closed.
- EXPORT/MUTATE/CRITICAL are disabled until server-bound approval and authorization are qualified.
- Never claim calibration or OOD detection without evidence; current heuristic abstains.
- Preflight FAIL or REQUIRE_HUMAN blocks execution. Postflight non-pass cannot produce an approved conclusion; only raw read-only observations are returned.
- Assurance audit tables are append-only and tenant-scoped.

## v0.5.1 gates
- One trust domain per cell; distinct operator and ingestion credentials.
- R1 only until full capture and replay exist. A SHA-256 digest is not a signature.
- Public connectors opt-in, no customer data leaves the cell. Never add arbitrary URL tools.
- No promotion with unexecuted mandatory test gates.

## v0.6 replay invariants
- Successful Geo execution must retain bounded, exact repository reads and immutable R2 capture; replay must not call a live repository or use historical approval as authorization.
- Context snapshots are scoped to one entity and known_at; never include later documents/links.
- Exact sealed bytes are authoritative for new records; JSONB is a projection. Preserve legacy digest layout.
- Do not expose full captures in ordinary API responses; no external egress; live connectors must use private local archives.
- R3/R4 remain unavailable. Replay equality does not imply correctness or calibrated confidence.
- See `docs/architecture/REPLAY_TIME_MACHINE.md` and `docs/releases/V0.6_ACTUAL_VERIFICATION.md` before extending the engine.

## v0.7 model invariants
- Optional loopback-only worker, separate credential, bounded fixed environmental algorithms, no arbitrary model loads or external calls.
- Outputs uncalibrated and source claims unverified; no automatic World State mutation or DecisionEnvelope equivalence.
- Capture before successful response, strict JSON, same-binary replay, explicit quotas. No R3/R4 claims.

## v0.9-dev.1 research invariants
- Never expose candidate code execution or production credentials. Fixed scoring and chronological holdouts; do not reselect after viewing the holdout.
- Public fixture tests are not confidential private grading. Report hashes are integrity, not signatures. No automatic production promotion.
- Run `bash tests/e2e/run_evolution.sh`; preserve the original negative benchmarks. See ADR 0008 and next-slice plan.

## v0.9-dev.2 research qualification
- Keep `prepare`, `freeze`, `grade` roles separate; selector sees only the public prefix. Use externally pinned frozen file digest and same-binary replay. Public historical data is not confidential or confirmatory. No reselection after grading, no automatic promotion. Run `bash tests/e2e/run_qualification.sh` and `bash tests/e2e/run_qualification_docker.sh` (latter requires Docker); never claim container gate without execution. See `docs/architecture/EVOLUTION_QUALIFICATION.md` and `docs/releases/V0.9_DEV2_ACTUAL_VERIFICATION.md`.

## v0.9-dev.3 advanced evolution
- Q3 is a new protocol, not comparable directly to Q2 on an expanded catalogue. Four logical islands, fixed ring migrations, one unique evaluation per strategy/genome; no private data in selection. Candidate IDs scoped by public prefix, seed, catalogue and budget. Keep profiles out of deterministic evidence. Validate the public search replay before grading, and keep public retrospective grades explicitly non-promotional. No generated code, signatures or confidential evaluation claimed. See `docs/architecture/EVOLUTION_ADVANCED.md`.

## v0.9-dev.4 trusted evolution
- Custodian and grader keys are distinct. Require external policy/head pins, exact input commitments, signed one-shot local slots and fail-closed incomplete entries. No candidate can promote, sign or change policies. No WORM or global one-shot claim. Keep public retrospective results non-promotional. Run `bash tests/e2e/run_trusted.sh`; Docker role mount gate remains unqualified. See ADR-0010 and `docs/architecture/EVOLUTION_TRUST.md`.

## v0.9-dev.5 research review
- Review is an offline research projection, never a production decision or model activation. Three distinct role keys, external policy/head/reviewer pins, default bounded authorization window. Historical audits remain compatible; legacy unbounded grading explicitly opt-in. Browser imports unverified; no upload. Run `bash tests/e2e/run_review.sh` and `node --test web/tests/research-review.test.mjs`. See ADR-0011.

## v0.9-dev.6 research catalogue
- Operator import revalidates signed evidence against independent pins; exact cell scope, one immutable review per policy/slot or run, no active model state. Local snapshots require a trusted directory and independent authoritative pin; no global fork prevention. Production reads pinned bytes only, no research credentials, DB mutation or network import. Run `SWP_CATALOG_E2E=1 bash tests/e2e/run_review.sh`, `node --test web/tests/*.test.mjs`, then compiled `bash tests/e2e/run_catalog_api.sh`. See ADR-0012.

## Pre-RC1 release invariants
- Require same-commit release-qualification aggregate gate and committed lockfiles. Do not claim RC1 or production readiness with unexecuted or failed gates. CI only uses public fixtures. No auto-tag, release, promotion or deployment. Browser and API image harnesses must run against real built services, not mocks. See ADR-0013 and actual verification.

## pre-RC1.2 qualification hardening
- Browser checks complete genome consistency and semantic graph reference coverage. It does not recompute the canonical Go review hash or verify signatures. Preserve Go verification and independent pins.
- Run `python3 scripts/qualify_local.py --out /tmp/swp-qualification-new` on a disposable Linux/macOS environment; local pass is not release permission. Missing or unknown CI conclusions block and retain a diagnostic report. Do not waive remote gates.

## RC2 transactional catalogue invariants
- Independent Go signed-review verification and external snapshot/head pins remain mandatory. No production HTTP write path; administrative admission uses an explicitly supplied operator DB credential.
- Preserve exact snapshot bytes, tenant scope, unique slots/runs, append-only review history and atomic single-successor CAS. Idempotency is limited to the exact current snapshot and original predecessor. Reject stale, forked or rewritten history.
- Optional DB read mode checks the independently pinned authoritative head on every GET; stale pin fails closed. Never auto-activate models. Qualify migration 0006, concurrency and real API/CLI E2E on disposable PostGIS. See ADR-0014.

## RC2 governance invariants
- Registry projection and snapshot/head admission are atomic. Preserve exact immutable review and candidate identity. Research-only records cannot be promoted or loaded as executable models.
- Prospective reviewer/policy revocation uses the same tenant lock as admission. Historical evidence remains available but is not current authorization. Governed DB access uses separate session login identities and RLS; no caller-controlled tenant GUC. Independent Go verification remains mandatory. Run the complete catalogue governance E2E, including restricted logins and actual backup/restore. See ADR-0015.

## RC2 model evidence invariants
- Independent engine and capture digests, authenticated same-binary replay and explicit operator association to an existing tenant-scoped bitemporal revision are required. No physical World State mutation, automatic association, promotion, calibration or private input disclosure.
- Model evidence is append-only, separate from observations and legacy replay envelopes. Enforce server link time and typed estimate/prediction/evaluation status. A distinct restricted login invokes the bounded SQL function. Catalogue DB mode requires a dedicated reader URL and exact scoped identity; no owner fallback. See ADR-0016 and run model evidence and governance E2E.

## Scoped world runtime and captured model context
- Migration 0009 scopes runtime access to one cell, grants only the required operations, and strict startup rejects owner/wrong-role connections. Never use development owner mode for customers.
- Context and Time Machine capture model evidence only for the exact revision and historical cutoff, preserve exact receipt bytes, verify digest/type/scope on render, and keep model outputs context-only. Empty additions must preserve legacy digest layout. No confidence uplift, physical mutation or automatic activation. Run inherited HTTP E2E under scoped runtime and model evidence context replay E2E. See ADR-0017.
