# ADR-0016 — Governed environmental model evidence

Status: implementation candidate; require actual same-commit release qualification.

## Decision

An operator may explicitly associate a previously captured local environmental analysis with a specific existing world-entity revision. This is a provenance edge, not a sensor observation, a validated physical relationship, a causal conclusion or model promotion. The model worker remains loopback-only, fixed-algorithm and isolated from PostGIS. The graph records the operator's association, not a verified geolocation or independent source attestation. No executable research artifact is loaded.

Migration 0008 adds a separate append-only evidence table with a tenant/entity/revision foreign key, capture and engine digests, exact serialized replay receipt bytes and digest, typed estimated/predicted/evaluation status, both context clocks and server link time. A dedicated restricted database login invokes a narrowly scoped security-definer function which validates its tenant identity, checks the specific revision at both supplied context clocks, verifies the receipt type and inserts atomically. No direct insert/update/delete access or general World State read is granted to that login. The same entity/capture and exact input is idempotent; inconsistent retries fail with HTTP 409. Capacity is bounded at 1024 links per cell, 128 KiB per receipt, paginated reads of at most 20 links. All historical reads filter by link knowledge time; context time never implies an earlier evidence admission. No physical entity, relation, confidence or observation is changed.

The Rust gateway obtains the receipt by authenticated same-binary replay, verifies match, expected capture digest, separately provisioned expected engine digest, known model type and confidence label. The link stores the exact Rust serialization of the replay receipt, not the original Go archive payload. The capture digest identifies that separately retained payload. The independent engine pin is not remote attestation; the loopback worker and API credential remain trusted. Source references in the original capture are caller-declared and unverified. Preserve the Go archive and original binary independently; no private raw model inputs are copied into the graph. A successful replay is not a scientific or R3/R4 claim. Existing capture and model endpoints are unchanged.

## Configure

Apply migration 0008 after 0001–0007, with backup and transaction. Create a dedicated restricted PostgreSQL LOGIN (no role membership, no superuser/BYPASSRLS, no ownership, no other grants). Provision once per cell:
```sh
psql -X -v ON_ERROR_STOP=1 "$MIGRATION_DATABASE_URL" \
  -v tenant=approved-cell -v evidence_role=swp_model_evidence \
  -f deploy/provision_model_evidence_role.sql
```

With postgres storage and the existing local model worker enabled, set SWP_MODEL_EVIDENCE_DB_URL via secret manager and SWP_MODEL_EVIDENCE_ENGINE_SHA256 from the independently approved worker binary. Both are required together; unset both to disable evidence linking. The world and evidence connections must refer to the same provisioned cell database. Reader credentials do not allow arbitrary world reads, and evidence credentials must not be shared with research roles or a customer cell. Direct possession of the evidence login is a trusted service boundary: the SQL function cannot verify an HTTP replay or independently authenticate the worker. Protect the login and do not distribute it to end users. Full platform identity, privileges, TLS and egress enforcement remain deployment requirements.

## API

Operator-only POST /api/v1/models/captures/{id}/evidence:
```json
{"entity_id":"entity UUID","revision_id":"revision UUID","valid_at":"2025-01-01T00:00:00Z","known_at":"2025-01-02T00:00:00Z","capture_sha256":"capture digest"}
```
Obtain the exact revision and clocks from GET /api/v1/world/entities/{id}?valid_at=...&known_at=..., and capture ID and digest from local inference. No automatic linking. The response includes inserted (false on an identical retry), epistemic_status, receipt digest and explicit non-authorization. Future context times are rejected.

Operator-only GET /api/v1/world/entities/{id}/model-evidence?known_at=... returns sealed-receipt projections with source_claims_verified=false, context clocks and link time. Use next_after as the after parameter with the same known_at to paginate. The result is a separate evidence projection; the existing GeoDSL/Context Agent, world snapshot and historical decision envelopes remain unchanged.

## Catalogue credential hardening

Database catalogue mode now requires an explicit SWP_RESEARCH_CATALOG_DB_URL. No owner/world-pool fallback. Both the API and admission CLI verify their exact login-to-cell capability, role membership, ownership and privileged attributes through migration 0008's identity function. Existing provisioned catalogue roles receive EXECUTE on the new function automatically; new roles use the updated provisioning script. File mode remains compatible. Explicit reader URL without independent DB pin fails closed.

## Verification

Run the inherited governance E2E and new model evidence E2E in a disposable migrated PostGIS database. Tests exercise real model worker, API and restricted database logins, wrong pin, wrong revision, cross-cell access, historical cutoff, retries/conflict, prediction versus estimate, unchanged physical state and restart. Catalogue tests include missing URL, wrong role and owner denial. Restore qualification from ADR-0015 remains active. All six release gates are mandatory. No production authorization, independent scientific qualification or full application RLS is claimed.

## Context integration

ADR-0017 adds a bounded, policy-gated historical Context Agent and Time Machine projection of these receipts. The original model evidence API and GeoDSL decision format remain compatible. See [ADR-0017](ADR-0017-SCOPED-WORLD-CONTEXT.md).
