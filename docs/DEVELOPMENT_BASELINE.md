# Historical development runbook

The following material preserves pre-RC1 instructions and historical status reports. Qualification status statements below refer to their original versions, not the current baseline. Use committed lockfiles (npm ci and Cargo --locked) for current builds.

# Sovereign World Platform — v0.9.0-rc.1-pre.2

**P0 qualification delta (same pre-release version):** fresh local baseline verification and stricter catalogue startup rejection oracle. See [P0 evidence and remaining gates](docs/releases/p0-qualification-delta/REPORT.md). No RC or production authorization.

**Qualification candidate only; not RC1 or production-qualified.** Adds semantic catalogue graph validation, complete genome consistency, fail-closed reporting for missing/unexpected CI conclusions, and a local qualification runner. See [actual verification](docs/releases/V0.9_PRE_RC1_PRE2_ACTUAL_VERIFICATION.md), [security delta](docs/security/AUDIT_V0.9_PRE_RC1_PRE2.md) and [GitHub qualification](docs/GITHUB_QUALIFICATION.md).

Run local diagnostic tests on Linux/macOS with Go, Node, Python and Bash installed: `python3 scripts/qualify_local.py --out /tmp/swp-qualification-new`. This runner never authorizes release. Use the actual GitHub workflow for Rust, PostGIS, React, Docker and dependency gates.

# Sovereign World Platform — v0.9.0-rc.1-pre.1

**Qualification candidate only; not RC1 or production-qualified.** Adds a fail-closed GitHub release gate, committed lockfile requirement, real-browser and API-image test harnesses, and browser validation corrections. Read [actual verification](docs/releases/V0.9_PRE_RC1_ACTUAL_VERIFICATION.md), [security delta](docs/security/AUDIT_V0.9_PRE_RC1.md) and [GitHub qualification](docs/GITHUB_QUALIFICATION.md). Local Go and parser tests passed; remote Rust, DB, browser and container gates are open. Lockfiles must be resolved and reviewed before the locked API Docker build will work.

# Sovereign World Platform — v0.9.0-dev.6 Research Catalogue

**Development candidate, not production qualified.** Adds verified tenant-scoped research import, immutable pinned catalogue snapshots, research-only model and evidence graph projections, optional read-only Rust API bridge and React viewer. No production state changes. See [actual verification](docs/releases/V0.9_DEV6_ACTUAL_VERIFICATION.md), [catalogue architecture](docs/architecture/EVOLUTION_CATALOGUE.md), [security delta](docs/security/AUDIT_V0.9_DEV6.md) and [GitHub qualification](docs/GITHUB_QUALIFICATION.md). Run `SWP_CATALOG_E2E=1 bash tests/e2e/run_review.sh` and `node --test web/tests/*.test.mjs`. Rust, browser and container gates remain unqualified. Q3 remains public retrospective and globally unqualified.


## Inherited v0.9.0-dev.1 development candidate

The first executable research-only Evolution Fabric slice is available in `research/evolution-fabric`. It runs bounded grid/random/evolutionary search against real CO2 and NOAA SST data, with deterministic reports and replay. The actual candidate was rejected on independent holdout; no automatic deployment. See [architecture](docs/architecture/EVOLUTION_FABRIC.md), [verification](docs/releases/V0.9_DEV1_ACTUAL_VERIFICATION.md), [audit](docs/security/AUDIT_V0.9_DEV1.md) and [offline report](docs/releases/v0.9.0-dev.1/report.html). Rust/PostGIS/frontend remain unqualified.

## Inherited v0.8.0 development candidate

The preceding v0.5 status is historical. See [audit](docs/security/AUDIT_V0.5.1.md), [external feeds](docs/data/PUBLIC_FEEDS.md), [verification status](docs/releases/V0.5.1_VERIFICATION.md). Do not expose this development build to untrusted networks. It is not a certified or fully verified product.

Run local dev with explicit credentials (use a secret manager in real deployments):

```sh
export SWP_CELL_TENANT=demo
export SWP_READ_TOKEN="$(openssl rand -hex 32)"
export SWP_INGEST_TOKEN="$(openssl rand -hex 32)"
export SWP_DB_PASSWORD="$(openssl rand -hex 24)"
docker compose -f deploy/docker-compose.yml up --build
# from web/ run npm install, then npm run dev; browser operator token is the read token.
```

Compose initializes migrations only for a fresh volume. Existing installations must back up, inspect data consistency, and apply pending migrations through `0005_replay_context.sql` in order via a privileged migration role with `psql -v ON_ERROR_STOP=1 --single-transaction`. Do not delete the database. The sample Compose uses an owner database role for local development only. Operator and ingestion credentials are distinct and scoped to one cell. TLS and restricted database role required outside loopback. `SWP_STORAGE_BACKEND` must be explicitly memory or postgres; memory is development only. No high-risk actions are enabled. Legacy records remain unchanged; new supported geo executions capture R2 read boundaries. Displayed scores are not empirical confidence calibration. Results are unverified observations.


## Optional local models (v0.7)

The Go worker implements four civil environmental statistical algorithms, strict request validation, local capture and same-binary replay. It is not a neural foundation model suite. It is disabled at the API unless explicitly enabled. To run both processes on the same host/network namespace (not the unmodified Compose example):

```sh
export SWP_CELL_TENANT=demo
export SWP_READ_TOKEN="$(openssl rand -hex 32)"
export SWP_INGEST_TOKEN="$(openssl rand -hex 32)"
export SWP_MODEL_TOKEN="$(openssl rand -hex 32)"
export SWP_MODEL_ARCHIVE="$(pwd)/private-model-captures"
export SWP_MODELS_ENABLED=true
export SWP_STORAGE_BACKEND=memory # development only
(cd services/environment-models && go build -o /tmp/swp-model-worker .)
/tmp/swp-model-worker &
cargo run -p swp-api
```

In another terminal with the same environment, call `GET /api/v1/models/registry` with the operator bearer token, or use the UI. Run `bash tests/e2e/run_model_worker.sh` with port 8091 free for the standalone executable tests. See [Model Fabric](docs/architecture/MODEL_FABRIC.md) and [verification](docs/releases/V0.7_ACTUAL_VERIFICATION.md). No model migration or external downloads are required for Go worker. Rust API requires its usual dependencies.

## Replay / Time Machine

See [architecture and API](docs/architecture/REPLAY_TIME_MACHINE.md), [ADR](docs/adr/ADR-0006-REPLAY-CAPTURE.md), and [actual verification](docs/releases/V0.6_ACTUAL_VERIFICATION.md). New decisions capture exact world reads. Use `POST /api/v1/decisions/{id}/replay` and `/compare`. Capture a selected entity's documentary context using `POST /api/v1/time-machine/entities/{id}/capture`; replay the resulting snapshot by ID. The UI includes separate replay and context capture panels. Full map rendering is not implemented.

Existing v0.5.1 database upgrade (backup first, privileged migration role):

```sh
psql -v ON_ERROR_STOP=1 --single-transaction "$DATABASE_URL" -f deploy/migrations/0005_replay_context.sql
```

Fresh local Compose installs all migrations. Do not run migration 0005 twice. No old decisions are rewritten.

### Connector archive

```sh
cd connectors/publicfeeds
go test -race -v ./...
go build -o swp-feeds .
# fixture only, no public network
./swp-feeds -feed usgs -file fixtures/usgs.json -api http://127.0.0.1:8080 -cell "$SWP_CELL_TENANT" -archive-dir /path/to/private/archive
# live pull explicitly enabled, private archive mandatory
./swp-feeds -feed usgs -allow-public-pull -api http://127.0.0.1:8080 -cell "$SWP_CELL_TENANT" -archive-dir /path/to/private/archive
```

Set `SWP_INGEST_TOKEN` using the cell's secret manager. Archive directory must be private (0700), local and under a trusted parent; the worker creates it if the parent exists. Do not reuse checkpoints for a reset or different database instance: configure a fresh archive root. The receipts are at-least-once acknowledgements, not distributed transactions. Retry uses identical raw content (or `-file` pointing at archived `response.json`), skips acknowledged batches, and may retry a committed batch if the process crashed before receipt write. The API handles same-latest observation retries; out-of-order data may be rejected. Inspect a stale lock and verify no writer is running before removing it manually. Store archive on customer-encrypted volume with quota. No credentials in archive. See data catalogue and verification report.

## v0.7.1 hardening
See `docs/releases/V0.7.1_VERIFICATION.md`. Captures are bound to the exact executable: retain the previous binary and archive for historical replay; use a new archive for the new engine. Local filesystem with advisory locking required.

## v0.8 environmental forecasting (experimental)

See [architecture and API](docs/architecture/ENVIRONMENTAL_WORLD_MODELS.md) and [verification](docs/releases/V0.8_ACTUAL_VERIFICATION.md). Load the synthetic forecast example in the UI or use the existing `/api/v1/models/infer` route. The optional forecast model is statistical, not neural. An observation can be submitted via `/api/v1/models/captures/{id}/evaluate`; the resulting capture is replayable. Use a fresh private archive per engine version; retain the old executable for earlier captures. No changes to the database schema are required by the worker. Do not treat empirical intervals as calibrated probabilities. The benchmark did not beat persistence on held-out targets, so there is no promotion claim.

## v0.9.0-dev.2 — Scientific qualification

Run `bash tests/e2e/run_qualification.sh` (Go 1.23+, Python 3, Linux tools). It exercises separate preparation, selection, frozen qualification, replay and negative cases. `bash tests/e2e/run_qualification_docker.sh` is the actual container boundary test (Docker required). See [architecture](docs/architecture/EVOLUTION_QUALIFICATION.md), [actual verification](docs/releases/V0.9_DEV2_ACTUAL_VERIFICATION.md), and [next tranche](docs/releases/V0.9_DEV3_NEXT_SLICE.md). Research results are retrospective only. The new selector receives a prefix, the grader receives the full datasets and custodian-pinned commitment. Neither can promote production models. The bundled Linux binary is ignored by Git; the archive integrity manifest is for the distributed ZIP, not the post-commit checkout.

For GitHub import and required checks, see [qualification runbook](docs/GITHUB_QUALIFICATION.md). View the [scientific benchmark report](docs/releases/v0.9.0-dev.2/report.html) offline.
