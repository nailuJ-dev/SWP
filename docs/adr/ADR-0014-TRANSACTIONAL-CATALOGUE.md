# ADR-0014 — Transactional research catalogue admission (RC2 first slice)

Status: implemented candidate; requires the same-commit release-qualification run.

## Decision

Keep the Go catalogue importer as the independent signature/ledger verifier. Do not accept research submissions over the production HTTP API. The operator transfers a verified canonical snapshot and independently retained digest and predecessor into an offline administrative process. The new Rust operator binary uses a separately supplied database credential. It checks bounds, exact bytes, scope, non-promotional state, duplicate review slots/runs and preservation of historical review values. It cannot authenticate a newly signed review on its own.

PostGIS migration 0006 stores exact bytes under (tenant, SHA-256), with database digest, scope, predecessor and generation constraints. Every new snapshot appends exactly one review; a genesis must contain one. A per-tenant transaction advisory lock, head row lock, CAS and unique predecessor/generation constraints prevent forks between cooperating writers. The head advances only one generation. Snapshot mutation/deletion/truncation and head rollback/deletion/truncation are refused by triggers. A retry of the exact current snapshot with its original predecessor is idempotent; stale history is not.

Database mode is optional and mutually exclusive with the inherited file mode. The API requires a separately supplied current head pin at startup and checks it on every GET. A head advance makes the old process return HTTP 503; restart with the independently approved pin. No hot activation or mutation endpoint is introduced.

## Operator usage

Back up and apply migration 0006 after 0001–0005 in a transaction. Use a disposable database for testing.

After the independent Go catalog-import workflow verifies the signed inputs, and catalog-verify validates the exact canonical snapshot, use:

```sh
export SWP_CELL_TENANT=approved-cell
export SWP_CATALOGUE_ADMIN_DATABASE_URL=... # inject through secret manager
export SWP_CATALOGUE_IMPORT_PATH=/private/verified/catalogue.json
export SWP_CATALOGUE_IMPORT_SHA256=... # independent digest
export SWP_CATALOGUE_EXPECTED_HEAD=... # original predecessor; 64 zeroes for genesis
cargo run --locked -p swp-api --bin swp-catalogue-admin
```

Set SWP_RESEARCH_CATALOG_DB_SHA256 to the independently approved current head for the API, select postgres storage, and leave the two file-mode variables unset. The API must use a separate restricted role with SELECT on the catalogue tables; the operator needs SELECT/INSERT on snapshots and SELECT/INSERT/UPDATE on heads. Do not grant the API role membership in the operator or schema-owner role. The sample dev Compose database uses an owner role and is not a production boundary.

## Limits

The database is authoritative within one configured trust domain; there is no cross-database consensus or WORM guarantee against a malicious privileged owner. The external pin remains mandatory. The Rust admission layer does not verify signatures independently, and requires trusted operator execution after the verified Go workflow. Snapshot count/size remain bounded by the inherited catalogue format. Direct database access must be governed separately. No production model activation, World State write, live reviewer revocation, executable artifact registry, or independent scientific superiority claim. Migration rollback is not an operational mechanism; backup/restore and role isolation need further qualification.

## Verification

New Rust tests check exact public fixture lineage, tamper, historical rewrite and promotional-state refusal. The core workflow applies migration 0006 and executes a real PostGIS/API/CLI E2E with exact-byte responses, concurrent idempotent retry, stale/fork refusal, SQL rollback/mutation refusal, cell authorization and restart. Synthetic modifications test the storage boundary only; Go signature verification remains separately exercised by Research Lane gates.
