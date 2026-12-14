# ADR-0017 — Scoped World runtime and captured model context

Status: implementation candidate. Require actual qualification on the final commit.

## Decision

Migration 0009 enables row-level security on the eleven existing tenant-scoped World, Knowledge and Assurance tables, including historical context snapshots. It uses a dedicated PostgreSQL login mapped to one cell and checks session identity and privileged attributes, not a mutable GUC. The role has SELECT/INSERT and only system_to UPDATE on world revisions. A trigger rejects all other changes and closing an already closed interval. No DELETE or TRUNCATE grants. Schema owner, migration/backup and separate catalogue/evidence credentials remain trusted and isolated. Existing database-wide uniqueness constraints and foreign keys can still reveal constraint conflicts to a compromised runtime; this is not a shared hostile multi-tenant database certification. Keep one trust domain per cell. Existing single-cell token authentication is unchanged; this is not OIDC/SSO.

Apply migration 0009 transactionally after 0001–0008, with a verified backup. Create a dedicated restricted LOGIN role without membership, ownership, unrelated grants or elevated privileges. Run:

```sh
psql -X -v ON_ERROR_STOP=1 "$MIGRATION_DATABASE_URL" \
  -v tenant=approved-cell -v runtime_role=swp_world_runtime \
  -f deploy/provision_world_runtime_role.sql
```

Set DATABASE_URL to that dedicated runtime login using the secret manager, SWP_STORAGE_BACKEND=postgres and SWP_REQUIRE_SCOPED_WORLD_DB=true. This explicit strict flag fails startup for a schema owner, unrelated role or wrong cell. The old development owner configuration remains available only for backward-compatible local diagnostics; never use it in a customer deployment. Review schema CREATE permissions, TLS, pg_hba and pre-existing grants. This does not enforce individual operator identities or provide HA.

## Model evidence in Context Agent

Context GET and Time Machine context capture now share the same historical read path and policy read preflight. If the optional Model Evidence store is enabled, fetch at most 20 immutable links to the exact selected revision with link time <= requested knowledge cutoff, ordered by capture ID. Reject over-capacity rather than silently truncating. Each retained model receipt has its exact serialized bytes, independent engine/capture identifiers, digest, scope and two association clocks. The renderer revalidates the bytes and type. Model results are a separate structured context projection (support=context, source_claims_verified=false, production_activation_authorized=false). They never become physical facts or increase confidence. Explicitly warn about unvalidated uncertainty and source assertions. Legacy captures without model evidence retain their serialization and digest via omitted empty fields. Replay uses only retained capture bytes and no model worker or live database reads except loading the sealed snapshot. The GeoDSL DecisionEnvelope can additionally reference an explicitly pinned context snapshot (request context_snapshot={snapshot_id,digest}). The snapshot must match the exact tenant, valid/known clocks and a revision returned by the query. The immutable reference is support=context with zero confidence, excluded from all claims. Replay verifies the sealed snapshot and rerenders its captured context before replaying the recorded geo reads; no live WorldRepository or worker call. The replay still uses the current deterministic engine, not R3/R4. Legacy requests omit the optional field and retain their digest layout.

## Verification

Existing memory and PostgreSQL HTTP E2E now use a restricted world runtime login for the PostgreSQL case, including decision replay and restart. Additional model evidence E2E provisions two separate world identities and two evidence identities, rejects owner/wrong-tenant startup, checks all eleven tables for cross-cell visibility, verifies denied writes, verifies historical exclusion, replayed receipt type/digest, unchanged physical facts, sealed context capture, explicitly pinned decision attachment, mismatched digest/time rejection, context-only confidence and restart. The previous catalogue/governance/restore E2Es remain mandatory. The same workload also measures 40 real HTTP snapshot reads and decision replays (4 concurrent clients); every response must match. These local fixture latencies are not a capacity/SLA claim. In CI, a second PostgreSQL container starts from the exact server image, with freshly provisioned fixture roles and passwords. The archive is restored and both catalogue and model context/decision replay are verified against externally retained original fixture digests, with the model worker stopped. This is cross-cluster recovery of the tested scope, not HA, RPO/RTO or live failover. No new dependency or automatic activation.

## Remaining boundaries

Full platform IAM, customer-specific TLS/egress, HA/load capacity, executable artifact governance, independent preregistered scientific qualification and calibration remain separate operational/research gates. The capture digest is not a signature and model replay does not validate observations. No production authorization.
