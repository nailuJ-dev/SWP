# Evolution Fabric — tenant-scoped evidence catalogue (dev.6)

## Boundary and semantics
The independently operated Go import command verifies the reviewer signature, policy, externally pinned ledger head, complete receipt chain, grade digest and frozen selection using the same verification path as `review-verify`. It rejects a mismatch between the explicitly configured cell scope and the signed scope. The accepted full signed review is recorded in a canonical immutable JSON snapshot, alongside a deterministic **research-only** model projection and evidence graph. This does not register an executable model, create a physical observation, assert a live production champion or promote a challenger. The authoritative production Model Registry and Living World Graph remain separate.

Each snapshot holds up to 64 reviews and 2 MiB. One immutable review per `(policy digest, ledger sequence)` or `(policy digest, run ID)` in a catalogue lineage; identical retries are byte-identical, contradictory decisions are rejected (even if correctly signed). A new review requires the exact preceding snapshot and independently retained SHA-256 pin; a genesis import has no predecessor. The operator must prevent forks and retain the current pin outside the research lane. Historical signatures are rechecked at import; catalogue verification later checks the exact pinned bytes and reconstructs projections, not the entire historical signature chain. Retain the original signed artefacts, policy, reviewer public key and appropriate ledger snapshot independently for audit.

`writeCatalog` creates a private temporary file, fsyncs it, publishes via an exclusive hard link and fsyncs the containing directory. Assumes a trusted local parent directory and filesystem supporting those operations. No overwrite; an error after publication may leave a complete file, requiring operator inspection. There is no global CAS, WORM, database transaction, HSM or distributed rollback protection. Multiple distinct output paths may form branches; a trusted operator selects the authoritative pin. SHA-256 is integrity against that pin, not authentication by itself.

Graph node kinds: `review`, `frozen_selection`, `grade`, `ledger_receipt`, `trust_policy`, `dataset`. Edges: `reviews`, `references_grade`, `anchored_at`, `under_policy`, `evaluates`, `evaluated_on`. Identity is kind + digest; ordering and deduplication are deterministic. Dataset hashes identify the reviewed dataset, not source attestations. No world-entity write or inferred physical state is produced.

## Operator import
Build the Go tool from `research/evolution-fabric` with `go build -trimpath -o swp-evolution .`. All inputs are operator-controlled paths in a private directory. Use external pins obtained independently, not hashes supplied by a candidate.

```sh
swp-evolution catalog-import -tenant CELL -policy POLICY -policy-pin POLICY_PIN \
  -head LEDGER_HEAD -ledger LEDGER -frozen FROZEN -reviewer-pub REVIEWER_PUB \
  -review REVIEW -out CATALOG_1.json
# Second distinct review: add -previous CATALOG_1.json -previous-pin PIN1
swp-evolution catalog-verify -tenant CELL -catalog-pin PIN1 -out CATALOG_1.json
```

The command prints the SHA-256 pin of the exact newly published bytes. Transfer the reviewed snapshot into a separate, read-only operator-controlled deployment directory. Retain the pin independently. Never copy private keys or research execution credentials into the API process. No network upload endpoint is supplied.

## Rust API bridge (implemented, not compiled here)
`SWP_RESEARCH_CATALOG_PATH` and `SWP_RESEARCH_CATALOG_SHA256` must both be set, or both absent (disabled by default). At startup the API loads at most 2 MiB of a regular file, verifies its exact SHA-256 and schema/cell/non-promotional state, then holds the bytes in memory. It trusts the independent operator's pin and does not reverify individual signatures or the complete graph itself. Incorrect pin or mismatched scope fails startup. Restart with a new approved file and pin to advance the snapshot; no hot reload or network writes. `GET /api/v1/research/catalog` serves exact bytes to the existing cell-bound operator credential only, with no-store middleware. Ingestor and POST are denied; no caller-controlled path. The endpoint returns 404 when disabled for an authorized operator. Existing production registry and world repository are unchanged; no DB migration is required.

The React catalogue viewer requests this same-origin endpoint only when the operator chooses to load it. It bounds response bytes and validates the display structure, clears its state and aborts in-flight requests when the operator credential changes. It shows research decisions, candidates and graph edges, not a browser-verified signature or active model. The existing offline review viewer is unchanged. React build and actual API HTTP tests are pending CI.

## Qualification
`SWP_CATALOG_E2E=1 bash tests/e2e/run_review.sh` runs the real Go end-to-end flow with disposable keys and two slots. `node --test web/tests/*.test.mjs` exercises the display parser and bounded response. After compiling Rust with `cargo build --locked -p swp-api`, run `bash tests/e2e/run_catalog_api.sh`. The packaged public snapshots and pins are demonstration artifacts, not independent trust anchors. The Go E2E regenerates complete evidence; the packaged snapshots alone do not include the full corresponding second ledger or keys. Keep real customer evidence out of Git.

## RC2 transactional admission candidate

The optional PostgreSQL-backed successor to this historical file-only design is specified in [ADR-0014](../adr/ADR-0014-TRANSACTIONAL-CATALOGUE.md). The inherited file mode remains supported. This does not replace the Go signature/ledger verifier or allow automatic model activation.

## Governed registry candidate

Migration 0007 adds a normalized research model/review projection, append-only prospective revocation, catalogue-specific RLS and the operator-only registry API. See [ADR-0015](../adr/ADR-0015-GOVERNED-RESEARCH-REGISTRY.md). No executable model or physical-world state transition is introduced.
