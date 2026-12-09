# Audit — baseline v0.8 and Evolution Fabric dev.1

Scope: supplied archive extracted; manifest verified, file inventory, source and architecture spot review of authentication, model gateway, worker archive/JSON/forecast/evaluation, connector parsing/transport, persistence/world-state transition, schema/migrations, CI and UI. Go tests/race/vet and worker process E2E executed, Python static contracts executed. This is a targeted source audit, not an exhaustive audit of every Rust path, dependency, DB migration or attack surface. No claims of a complete penetration test or supply-chain clearance.

| Finding | Severity / status | Evidence and action |
|---|---|---|
| USGS/EONET null numeric coordinate silently converted into 0 | High data integrity / fixed | `connectors/publicfeeds/feeds_test.go:TestNullCoordinateRejected` RED for both providers, GREEN after pointer decoding and explicit finite/count validation. Preserves valid zero. |
| Research file symlink accepted in initial implementation | Medium / fixed | `TestInputFilesAndNoOverwrite` RED then GREEN; bounded regular file pre/post identity checks. Trusted parent required; not a hostile-local-user filesystem sandbox. |
| Postgres batch sorted by tenant/entity/system time; memory batch processed in incoming order | Medium / open | Both use shared transition; out-of-order batches may differ. Do not patch uncompiled Rust without a functional DB parity gate; add differential tests. |
| Events/relations memory append unconditionally; Postgres primary keys/constraints | Medium / open | Contract parity and validation not qualified. |
| Database `Row::get` can panic on unexpected schema/type; unknown epistemic status mapped to observed | Medium / open | Schema CHECK limits ordinary inputs; fail-closed decoding and fallible row mapping require Rust tests. |
| DB tenant context is app-scoped; no RLS/OIDC/individual operator identity | High release blocker / inherited | Auth token derives cell tenant and actor; one cell trust boundary; dev DB role not production. |
| Lack of dependency lockfiles | High release blocker / inherited | No Cargo.lock or package-lock.json; no dependency graph resolved or vulnerability scan. Rust and npm registry unavailable. |
| UI map is a placeholder rather than a GIS renderer; voice transcript test only | Product blocker / inherited | React component has no MapLibre dependency; no real ASR. |
| Local worker and archive trust assumptions, no shared distributed lock | Medium / inherited | Local-only worker, separate credential, advisory lock, same engine replay; privileged local writers can alter records and hashes. |
| Candidate evaluator separation is logical, not physical | High for untrusted code / intentionally bounded | No code execution, no secrets, no production route. Do not run against untrusted local paths or allow arbitrary generators. |
| Research run report no-overwrite but not WORM | Medium / open | Exact byte replay detects modifications relative to retained binary/data; SHA not authentication; require signed append-only storage. |
| Forecast uncertainty uncalibrated; historical public test sets | Scientific blocker / open | Negative v0.8 benchmark retained, independent SST used once in dev.1, no generalization guarantee. |

SQL migrations 0001–0005 unchanged; composite foreign keys and append-only triggers present by source review, not migration execution. No new DB table or production API route. Security regression tests cover specific fixes and existing Go cases only. The new Docker sandbox is a configuration proposal not executed. No dependency vulnerability scan, fuzz campaign, load test, browser test, formal verification, backup/restore or production certification performed. Gate remains closed.
