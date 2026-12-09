# Replay & Time Machine — v0.6.0

## Scope and trust boundary

The deterministic read-only GeoDSL engine is recorded at its repository read boundary. The original query, compiled AST, canonical DSL, tool plan, valid time, knowledge time, returned rows (including filtered-out rows), policy report and final result are bound to one immutable DecisionEnvelope. Recording is tenant-scoped. A successful capture is stored atomically with the decision. There is no network or database client in `FrozenWorld`; a missing, additional, reordered, wrong-argument or wrong-tenant read aborts replay. Replaying a captured query does not invoke a live sensor, LLM or the WorldRepository. The API itself reads the archive from its local configured repository; OS-level network isolation is not yet a dedicated replay worker.

The replay runs the **current** compiled engine on recorded reads. Recompilation of canonical DSL, equality of AST and execution plan, and complete consumption of recorded reads are required. The report compares JSON result values, including ordered arrays, and returns SHA-256 result digests with sorted object keys. Differences contain JSON Pointer paths and categories, not full changed values. Differences are capped at 64; object-key order is irrelevant, array order is meaningful, no float tolerance or causal interpretation. A match does not establish correctness of an observation, empirical confidence, or equivalence of the entire runtime environment. Replay does not grant historical permissions: the current read policy is evaluated first. Sensitive action execution stays disabled.

R1 = legacy record without captured inputs. R2 = successful capture of the supported deterministic read boundary; matching replay is reported separately. R3/R4 are not awarded. Legacy envelopes are never rewritten: optional `replay_trace` is omitted when absent, preserving the old serialized layout. Historical levels stored in old records are not treated as current reproducibility attestations. No automatic replay of legacy decisions without captured reads. SHA-256 is integrity checking, not a cryptographic signature or proof against a malicious database owner.

### Bounds

- 4 MiB maximum serialized Geo replay trace; 501 maximum reads (one snapshot and up to 500 histories), inherited per-read cardinality bounds; overflow fails closed before an envelope is persisted. The capture limit is not a full database query memory limit; server-side byte limits are a further hardening item.
- Four concurrent capture/replay/compare operations per API process, shared by geo and documentary capture. Inherited 5-second Map Agent execution budget. Rate limits and storage quotas at ingress/database remain required.
- API audit projection excludes unfiltered capture rows. A successful replay can return the original filtered result only; normal audit response digest refers to the full stored envelope, not the projection.
- `known_at` in future rejected on capture. There is no global transaction snapshot across independent repository calls; the exact returned inputs, not an asserted atomic global database view, are replayed. Backdated knowledge ingestion and late-corrected data require a later temporal design review.

## Documentary context capture

`ContextCapture` stores the selected entity revision, valid/known times, query, top_k, linked document metadata, chunks, eligible evidence links and the matching graph edges used by the deterministic retrieval pipeline. Links with `linked_at > known_at` and documents with `ingested_at > known_at` are excluded. Tenant, parent document/chunk and selected-entity consistency are checked. Inputs have stable order, a 4 MiB byte ceiling, 64 documents, 256 links, 2,048 chunks and 500 edges. A missing parent fails closed. The snapshot is specific to one entity, not a globally consistent Knowledge Graph snapshot. The current retrieval is lexical/graph ranking, not full model-based semantic retrieval. The immutable snapshot holds inputs and rendered citations. Pure `render_context` replays without a knowledge or world repository. Documentation is untrusted reference material, not executable instructions or verified maintenance guidance.

## Storage and migration

`0005_replay_context.sql` adds nullable `sealed_bytes` to the existing append-only decision table (legacy rows stay unchanged), and a separate append-only `context_snapshots` table. New writes create JSONB projection from exact sealed bytes in SQL; check constraints ensure projection equality. Reads verify record digest and tenant/id. JSONB alone is not used as a canonical byte representation. The memory backend is volatile, for development. PostGIS persistence and append-only trigger behavior must be qualified in CI. Neither replay report nor comparison report is persisted in a separate attempt ledger yet; original artifacts are persisted.

## API (all routes require operator token, same cell)

| Method | Route | Function |
|---|---|---|
| POST | `/api/v1/geo/execute` | Execute read-only query and capture R2 boundary |
| POST | `/api/v1/decisions/{id}/replay` | Replay captured reads, compare original output |
| POST | `/api/v1/decisions/{id}/compare` | Compare stored output to `other_decision_id`; reports both clocks and digests |
| POST | `/api/v1/time-machine/entities/{id}/capture` | Capture selected documentary context; body `valid_at`, `known_at`, optional `q`, `top_k` |
| GET | `/api/v1/time-machine/snapshots/{id}` | View scoped projection, no full input dump |
| POST | `/api/v1/time-machine/snapshots/{id}/replay` | Re-render from captured inputs and compare |

## Regression corpus

`crates/replay/tests/replay_flow.rs`: frozen inputs after live changes, rejected rows retained, tenant mismatch, missing/additional/reordered reads, semantic difference and bounded output, write rejection. `crates/context-agent/tests/history.rs`: late document exclusion, immutable snapshots, tenant isolation, no repository needed to render, tamper rejection. `tests/e2e/test_http.py`: HTTP auth, bitemporal transitions, replay, compare, document cutoff, connector repeat and capture. `tests/e2e/verify_restart.py`: restart the API on same PostGIS DB, then replay both artifacts. Go fixtures and local HTTP tests qualify the raw feed boundary. Corpus is manually curated, not automatically generated by a failure-mining system.

## Deliberately deferred

Whole-world transactional snapshots; separate replay worker with restricted network and pinned OCI/model/tool artifacts; per-actor identity/OIDC, audit of replay attempts, signed attestations, retention/quota management and deletion procedures compliant with customer policy; exact model execution replay and R3/R4; general stream offsets and MQTT/Kafka/STAC connectors; true counterfactual simulation (comparing two outputs is not a causal model); automatic failure-to-regression pipeline. The UI remains a prototype and has no full GIS map renderer or real ASR integration. These are not claimed as completed.
