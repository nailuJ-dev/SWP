# Sovereign World Platform (SWP)

**Probabilistic intelligence. Deterministic assurance.**

Sovereign World Platform is a Rust-first, customer-controlled physical-world intelligence platform under development. It aims to turn heterogeneous geospatial observations, sensor measurements and documentary knowledge into a living, time-aware model of the physical environment, enabling operators to understand change, explore evidence, assess uncertainty and evaluate future scenarios.

SWP is designed for civil infrastructure resilience, maritime and ocean science, energy, industry and environmental monitoring. Its distinctive principle is to separate uncertain observations and predictions from deterministic evidence, authorization and reproducibility controls. It supports human decision-making; it does not autonomously control physical systems or weapons.

## Project status

| Baseline | Status |
| --- | --- |
| RC1 technical qualification | Passed: six mandatory gates, 12/12 GitHub Actions jobs on [qualified commit](https://github.com/nailuJ-dev/SWP/commit/6e47868a2d00bb192d0bdecc1618ecf64b572d07) |
| Main integration | [Passing main campaign](https://github.com/nailuJ-dev/SWP/actions/runs/48327686116) |
| Source version | 0.9.0-rc.1-pre.2 retained at qualification |
| RC2 | Transactional catalogue, persistent research registry, prospective revocation and governed model evidence candidate. Executable model lifecycle remains out of scope. |
| Production authorization | Not granted |

See the [original qualification run](https://github.com/nailuJ-dev/SWP/actions/runs/48312631849) for executed tests and the release-gate evidence. Technical qualification is not an operational certification, a scientific performance claim or an authorization to deploy on untrusted networks.

## The physical-world intelligence loop

```text
Observe -> Normalize -> Fuse -> Understand -> Remember
    ^                                        |
    |                                        v
Measure outcomes <- Human decision <- Verify <- Predict / Simulate
    |
    +--> Isolated research -> Independent evaluation -> Human review
                              (no automatic deployment)
```

The loop describes the target architecture. The current platform implements selected ingestion, temporal state, retrieval, assurance, replay and bounded statistical research capabilities. Full multimodal fusion, causal simulation and controlled model deployment remain future work.

## Current capabilities

| Capability | Implemented and exercised scope |
| --- | --- |
| Living World State | Bitemporal point entities, events and relations; memory and PostgreSQL/PostGIS repositories; historical queries distinguish valid time from knowledge time. |
| Data ingestion | Authenticated source registration and bounded GeoJSON point ingestion; USGS earthquake and NASA EONET adapters with local fixtures, raw capture, receipts and retry. Live provider operation requires separate qualification. |
| Knowledge & Evidence Graph | Deterministic text/Markdown ingestion, chunking, content hashes, graph edges, lexical/graph retrieval and entity-linked citations. Binary formats require approved extractors. |
| Agentic Geo | Typed GeoDSL, bounded read/analyze tools, semantic validation, explicit capabilities, policy preflight and transcript-to-intent validation. No arbitrary shell, direct agent DB access, or active speech recognition integration. |
| Assurance Fabric | Versioned policy, deterministic verification, evidence/tool records, immutable DecisionEnvelope, audit-safe ReasoningRecord and conservative abstention. Scores are not empirically calibrated. |
| Time Machine | R2 capture of supported GeoDSL repository reads; offline deterministic replay, result comparison and historical documentary context snapshots. No whole-world atomic snapshot or R3/R4 claim. |
| Model Fabric | Optional local Go CPU worker: MAD anomaly candidates, NDVI summaries, SAR power summaries, scalar fusion and scalar forecasting; bounded input, capture, replay and later observed-value evaluation. |
| Evolution Fabric | Bounded candidate search, grid/random/evolutionary methods, behavioral archives, logical islands, evaluation budgets, lineage, negative-result retention and deterministic replay. |
| Research governance | Separate custodian, grader and reviewer keys; signed Ed25519 evidence, externally pinned ledger and policy, local one-shot slots and independent human review. |
| Research catalogue | Operator-verified immutable local snapshots, research-only model/evidence projections, exact-byte pinned read-only API and browser viewer. No executable model activation. |
| Operator interface | React panels for world queries, context, assurance, replay, model experiments and research catalogue. Real-browser tests pass; full interactive GIS/3D is future work. |

### Why time and evidence matter

SWP distinguishes **when a condition was true** (valid time) from **when it became known** (knowledge/system time). A later observation must not silently rewrite what an operator could have known at an earlier date. Supported decisions retain the inputs actually returned by repositories, the typed tool plan and the output, so that replay can compare results without re-querying live repositories.

A digest establishes integrity relative to a trusted reference; it does not establish truth. A signature authenticates possession of a trusted role key; it does not establish scientific correctness. The system records evidence and verifier outputs, not private reasoning traces.

### Research and adaptive models

Evolution Fabric is an isolated research environment, not a self-deploying agent. It proposes bounded candidate configurations, freezes selection before grading, evaluates chronological holdouts and records rejection as well as success. The existing public CO2, sea-surface temperature and solar-activity experiments are retrospective; evolutionary search has not established superiority over simpler baselines. No current model is promoted on that basis.

## Architecture

```mermaid
flowchart TD
    S[Approved public feeds / customer sensor gateways] --> I[Ingestion and provenance]
    I --> W[Bitemporal World State / PostGIS]
    D[Approved documents] --> K[Knowledge and Evidence Graph]
    W --> G[Typed GeoDSL and bounded agents]
    K --> G
    G --> A[Policy, verification and assurance]
    A --> T[Decision envelopes and Time Machine]
    M[Local environmental models] --> A
    R[Isolated Evolution Fabric] --> H[Independent grading and human review]
    H --> C[Pinned research catalogue]
    C --> U[Operator interface / API]
    A --> U
    T --> U
    H -. future controlled admission .-> F[Operational Model Registry]
```

| Layer | Stack |
| --- | --- |
| Production core and API | Rust, Tokio, Axum, SQLx |
| Data plane | PostgreSQL, PostGIS, exact sealed bytes and JSONB projections |
| Workers and research | Go; Python for validation and research tooling |
| Operator application | React, JSX, Vite |
| Packaging | Docker / Compose for local development; orchestrated sovereign deployments planned |
| Verification | Rust tests, Python contracts, Go race/vet, Playwright, real HTTP/PostGIS and Docker E2E, RustSec/npm audits |

## Planned domain packs

Domain packs are proposed civil applications of the shared architecture. None of the following dedicated packs is presently claimed operational. Each requires source authorization, domain-specific physics, data quality controls, independent validation and operator acceptance.

| Domain | Planned inputs and methods | Intended civil applications |
| --- | --- | --- |
| Maritime and coastal | Meteorological and oceanographic observations, tide/current/wave products, port infrastructure data, coastal GIS | Port resilience, navigation-environment awareness, coastal flooding and marine pollution assessment |
| Subsea and ocean science | Bathymetry, sound-speed profiles, temperature/salinity/depth, ocean currents, approved environmental acoustic measurements | Habitat monitoring, underwater environmental characterization, subsea cable and pipeline condition monitoring, survey planning for civil infrastructure |
| Hydrology and water | Gauge data, precipitation, catchment and water-network GIS, water quality | Flood and drought assessment, reservoir and watershed monitoring, infrastructure resilience |
| Energy and utilities | Asset GIS, SCADA and authorized telemetry, weather, demand and generation series | Asset health, renewable variability, outage impact and maintenance prioritization |
| Atmosphere and climate | Weather stations, reanalysis, atmospheric composition, climate series | Environmental anomalies, heat and air-quality exposure, climate-risk scenarios |
| Earth observation and land | Multispectral/thermal/radar imagery, terrain, land-cover products | Vegetation stress, wildfire/environmental change, land-use and infrastructure exposure |
| Industrial and urban systems | Asset inventories, maintenance records, IoT and environmental sensors | Facility context, evidence-linked maintenance, industrial and urban resilience |
| Civil telecommunications | Authorized network telemetry, coverage maps, weather and infrastructure data | Service continuity, environmental exposure and infrastructure health |

The marine/subsea roadmap includes 3D environmental fields, uncertainty-aware interpolation and physical model validation. It excludes military targeting, vessel or submarine identification/tracking, tactical acoustic exploitation and autonomous sensor or weapons tasking.

## Future capabilities and release roadmap

| Milestone | Target outcome |
| --- | --- |
| v0.9 RC2 | Persistent tenant-scoped evidence catalogue, transactional head compare-and-swap, idempotency, governed research-model records, revocation and auditable lineage; no automatic activation. |
| v0.9 final | Independent scientific qualification on preregistered holdouts, uncertainty calibration, evidence-linked model evaluation and complete operator workflows. |
| v0.10 Sovereign Scale | OIDC/SSO, granular authorization, RLS, workload identity, secrets/key management, egress enforcement, backup/restore, observability, load testing, deployment automation and high availability. |
| v1.0 | Production-ready civil domain packs, connector SDK, documented APIs, customer installation/onboarding, operational support and independent security/acceptance evidence. |

Cross-cutting backlog: geospatial raster and vector adapters (STAC/COG, OGC), time-series streaming, local speech adapters, full 2D/3D GIS, safe model-artifact loading, spatiotemporal forecasting, data assimilation, physical simulation and resource-aware research. Candidate public sources include Copernicus/Sentinel, NOAA, NASA, Hub'Eau and IGN; availability, licenses and integration must be verified before use. See the [source catalogue](docs/data/PUBLIC_FEEDS.md) and [roadmap](docs/product/ROADMAP_TO_V1.md).

## Quick start (local development only)

Requirements: Rust 1.94 or later compatible toolchain, Node.js 22.12+, Go 1.24, Python 3.12, Docker Compose and OpenSSL. Use the committed dependency locks.

```bash
export SWP_CELL_TENANT=demo
export SWP_READ_TOKEN="$(openssl rand -hex 32)"
export SWP_INGEST_TOKEN="$(openssl rand -hex 32)"
export SWP_DB_PASSWORD="$(openssl rand -hex 24)"
docker compose -f deploy/docker-compose.yml up --build
```

In a second terminal:

```bash
cd web
npm ci
npm run dev
```

Open the loopback Vite URL and use the read token as operator credential. Do not expose this development deployment to untrusted networks. Compose initializes migrations only on an empty database volume; back up existing installations and apply pending migrations in order with a privileged migration role. Never delete existing data merely to upgrade.

For optional models, offline connectors, historical replay and research import, consult the [development runbook](docs/DEVELOPMENT_BASELINE.md). Use private directories and independent pins for real evidence; never commit customer data or credentials.

## Verification

```bash
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
python3 -m unittest discover -s tests/contracts -v
python3 scripts/verify.py
(cd web && npm ci && npm run build && node --test tests/*.test.mjs)
```

PostGIS tests require a disposable migrated database and DATABASE_URL. Full qualification includes actual browser, API image, dependency audits and research isolation jobs: [GitHub qualification runbook](docs/GITHUB_QUALIFICATION.md). Local diagnostics do not substitute for the six same-commit gates.

## Security and governance

- Customer-controlled data plane; external data acquisition is opt-in. Network egress enforcement is a deployment responsibility.
- One trust cell per customer/classification domain until full identity and RLS are qualified.
- Separate operator, ingestion and model credentials; research workloads do not receive production credentials.
- Immutable evidence and current authorization before replay; no automatic model promotion or autonomous physical actuation.
- Known limitations include local trust anchors, no production IAM/RLS/HA qualification, no empirical confidence calibration, and a remaining RustSec maintenance advisory for chrono.

Read [SECURITY.md](SECURITY.md) before deployment. Report vulnerabilities privately.

## Further documentation

- [Product baseline](docs/product/PRD.md)
- [Agentic Geo](docs/architecture/AGENTIC_GEO.md)
- [Assurance Fabric](docs/architecture/ASSURANCE_FABRIC.md)
- [Replay & Time Machine](docs/architecture/REPLAY_TIME_MACHINE.md)
- [Model Fabric](docs/architecture/MODEL_FABRIC.md)
- [Environmental forecasting](docs/architecture/ENVIRONMENTAL_WORLD_MODELS.md)
- [Evolution Fabric](docs/architecture/EVOLUTION_FABRIC.md)
- [Research catalogue](docs/architecture/EVOLUTION_CATALOGUE.md)
- [Transactional catalogue admission](docs/adr/ADR-0014-TRANSACTIONAL-CATALOGUE.md)
- [Governed research registry and restricted PostgreSQL roles](docs/adr/ADR-0015-GOVERNED-RESEARCH-REGISTRY.md)
- [Governed environmental model evidence](docs/adr/ADR-0016-MODEL-EVIDENCE.md)
- [Scoped World runtime and captured model context](docs/adr/ADR-0017-SCOPED-WORLD-CONTEXT.md)
- [Canonical engineering constraints](AGENTS.md)

## License

The workspace declares a proprietary license. Public repository visibility does not grant open-source redistribution or commercial-use rights. Third-party components and data retain their respective licenses.
