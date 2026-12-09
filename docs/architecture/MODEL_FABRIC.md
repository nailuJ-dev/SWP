# v0.7 — Local environmental Model Fabric

Scope: civil environmental analysis of explicitly supplied, non-georeferenced numeric observations. No object detection, identification, tracking, target analysis, external sensor control or autonomous decision. The existing map and world-state functions are not coupled to this worker. Results are descriptive candidates and never modify World State automatically. No model is downloaded or dynamically executed.

## Execution boundary

The Rust gateway is disabled unless `SWP_MODELS_ENABLED=true`. It uses a fixed loopback endpoint, a distinct service credential, server-derived tenant, no proxy, redirects disabled, bounded request/response and concurrency. The Go worker accepts only a fixed registry of local CPU algorithms and has no external data fetcher or plugin execution. The worker must share the API network namespace (same host or same pod) and use a separate private writable volume. It listens only on 127.0.0.1:8091. Never expose the worker port or route it through a public ingress. No Kubernetes chart is supplied in this release; deployment, OS egress isolation and volume encryption require qualification. One writer/process per private archive. Use a dedicated filesystem with owner-only access, same trust domain as the API. No externally accessible raw-input endpoint.

| Model ID | Inputs | Algorithm / result | Limitation |
|---|---|---|---|
| environment.series-mad.v1 | scalar reference >=8 samples + new observation, explicit unit | median, median absolute deviation, modified z-score; >3.5 flags candidate | no time prediction, no drift adaptation or calibrated probability; zero MAD abstains |
| environment.ndvi-summary.v1 | paired red/NIR reflectance in [0,1] | mean of valid (NIR-red)/(NIR+red) | arrays already aligned and corrected; no image segmentation or geolocation |
| environment.sar-power-summary.v1 | nonnegative pre-calibrated linear power samples | mean, median, count | no SAR image decoding, calibration, spatial processing or detection |
| environment.scalar-fusion.v1 | same environmental quantity and unit, shared RFC3339 observation time, distinct declared source IDs | median, minimum, maximum, range | not probabilistic; no proof of independence, co-location or measurement compatibility |

Omit `model` to route according to exactly one supplied modality. Explicit incompatible model IDs reject. Sources require unique IDs and lowercase SHA-256 digests, but these are **caller assertions**, not verified bytes or Source Registry attestations. No calibrated confidence or OOD qualification. Finite input, bounded magnitude, arrays <=16384, sources <=64. Input <=1 MiB, strict JSON (no null, duplicates, unknown fields, missing scalar values). No shell access or arbitrary network destinations.

## Capture and replay

Every successful inference must durably create a new bounded file with a random ID; the capture records the tenant, actor role, timestamp, executable SHA-256, canonical input and output, plus digest over exact JSON payload. Atomic hard-link publication (no overwrite), fsync, 0700 directory/0600 files, 1024 captures and 128 MiB default quotas, 4 concurrent requests. No automatic deletion; operator must manage retention offline. A corrupt file, engine mismatch or missing capture fails closed. Replay recomputes from recorded inputs with the same executable identity and compares serialized outputs. This is inference-only replay, not an assurance DecisionEnvelope, not R3/R4, and not cryptographic signature or proof of correctness. A privileged local attacker can rewrite files and digests; WORM/HMAC/signatures, encrypted volumes, provenance registration and individual identities remain outstanding. Same binary is necessary but not a guarantee of matching execution across heterogeneous hardware. Equality is checked rather than presumed. Inference capture stores normalized inputs, not original file bytes; external raw feeds continue to use v0.6 archive.

## API (operator only)

- GET `/api/v1/models/registry`
- POST `/api/v1/models/infer`
- POST `/api/v1/models/captures/{id}/replay` (body ignored by gateway; worker gets `{}`)

See `tests/e2e/test_models.py` and `services/environment-models/models_test.go` for examples. Existing ingestion credentials cannot access these routes. The model worker has no access to PostGIS or existing model/policy storage. The UI JSON panel is a developer prototype, not production UX. Both old and new captures are separate stores; no database migration is needed.

## Research backlog (not implemented)

ONNX/GPU inference with signed artifacts and safe loading, civil remote sensing foundation models, image adapters, labeled environmental datasets, held-out benchmark and calibration, local adaptation, scientific validation, provenance links into Evidence Graph, model lifecycle and promotion gates. No open-vocabulary detector or few-shot learned model is supplied. No autonomous deployment. The existing public feed connectors are unchanged; acquisition-to-model orchestration and raster connectors remain future work.

## RC2 governed evidence links

The optional integration in [ADR-0016](../adr/ADR-0016-MODEL-EVIDENCE.md) adds explicit replay-verified receipt links to historical World State revisions. The worker remains isolated, raw inputs remain in its private archive, and no physical state is updated. This supersedes only the historical statement that the two stores have no links.
