# ADR-0015 — Governed research registry and restricted catalogue roles

Status: implementation candidate; actual same-commit CI evidence is required.

## Decision and scope

Migration 0007 projects admitted canonical research snapshots into immutable model versions (identity = frozen selection SHA-256) and review records (identity = policy digest + ledger sequence, with unique policy/run). A model record is research-only, never an executable artifact or an operational champion. The normalized reviews retain their source snapshot, frozen candidate, grader artifact, ledger head, policy, reviewer and decision. The existing pinned evidence graph supplies the corresponding dataset and relationship evidence; no research claim is written as an observed physical entity.

Projection is synchronous with the original transaction. Existing 0006 lineages are backfilled in generation order; inconsistent history fails the migration. Database triggers reject historical rewrites, candidate mismatches, missing model evidence and orphan snapshot commits. The SQL projection is validated against the pinned source again on registry reads. No new Rust/Go/npm dependency is introduced.

Revocation is an append-only event scoped to the tenant and either the exact reviewer public-key hex or trust-policy SHA-256. A dedicated governor login writes the reason; PostgreSQL records the session identity and time. Revocation and new admissions share the per-tenant advisory lock. After revocation commits, newly admitted reviews under that authority fail closed. Previously admitted records remain immutable and readable as historical evidence, with live authorization_revoked status in the registry. A retry of already committed data is not a new admission. Revocation cannot be reversed by an ordinary governor. Revoking a policy also covers its custodian/grader permissions at this admission boundary; it is not a global key revocation service for offline research tools. A changed, independently pinned policy can authorize new research after the existing offline verification protocol. No automatic promotion.

## Provisioning

Back up existing databases. Apply migration 0007 once, after 0001–0006, in a single transaction using the schema owner:
```sh
psql -X -v ON_ERROR_STOP=1 --single-transaction "$MIGRATION_DATABASE_URL" -f deploy/migrations/0007_research_governance.sql
```

Create three distinct dedicated PostgreSQL LOGIN roles without superuser, BYPASSRLS, CREATE ROLE, CREATE DATABASE, replication, role membership, schema ownership or any other grants. Supply their credentials via the customer's secret manager, not Git or command arguments. Run the provisioning script once per cell (role names are safely quoted by psql):
```sh
psql -X -v ON_ERROR_STOP=1 "$MIGRATION_DATABASE_URL" \
  -v tenant=approved-cell -v reader=swp_cat_reader \
  -v admitter=swp_cat_admitter -v governor=swp_cat_governor \
  -f deploy/provision_catalogue_roles.sql
```
Only the migration owner manages the login-to-cell mapping. Reader: SELECT. Admitter: SELECT plus controlled snapshot insert and head advance; no writes to registry or revocations. Governor: SELECT and append-only revocation. RLS uses session_user, not a mutable tenant GUC. No shared login or connection pool across cells. PostgreSQL authentication/pg_hba, TLS, dedicated database and schema-owner isolation are deployment responsibilities. Revoke PUBLIC CREATE on application schemas, review pre-existing privileges and set appropriate per-role statement/idle transaction timeouts and connection limits. The existing world-state pool and the sample Compose database owner remain separate concerns; this migration is not global platform RLS.

Use the original Go verification and independently retained pins, then swp-catalogue-admin as described in ADR-0014, with SWP_CATALOGUE_ADMIN_DATABASE_URL set to the admitter login. Set SWP_RESEARCH_CATALOG_DB_URL to the reader login for the API, along with SWP_RESEARCH_CATALOG_DB_SHA256 and postgres storage. Migration 0008 removes the former development fallback. The dedicated reader URL and exact restricted login identity are mandatory in database mode; see [ADR-0016](ADR-0016-MODEL-EVIDENCE.md).

For an authorized governor, revoke through parameterized SQL (example psql variables):
```sql
INSERT INTO research_revocations(tenant_id,kind,digest,reason)
VALUES (:'tenant', :'kind', :'digest', :'reason');
```
Here kind is reviewer or policy, digest is the exact 64-character identifier, and reason is a nonempty bounded operator explanation. This command must be run through an authenticated governance login, not an operator HTTP token. Retain the revocation log and independent trust anchors outside the research lane.

## API

GET /api/v1/research/catalog returns the unchanged sealed research snapshot, marked with X-SWP-Catalogue-Purpose: historical-research-evidence. This historical representation is not the current authorization view. GET /api/v1/research/registry returns the current pinned registry (scope, catalogue_sha256, generation, models, reviews with authorization_revoked, production_activation_authorized=false). It is operator-only, no-store, and unavailable in file-only mode. Both routes fail closed for stale pins. Read timeouts are bounded. The UI remains a historical catalogue viewer; consumers must consult the registry endpoint for current governance state.

## Verification and recovery

The core workflow provisions actual restricted PostgreSQL logins and runs the inherited CAS/restart scenario through them. Additional E2E cases exercise cross-cell invisibility, denied privileges, live revocation, rejection of a new revoked review, atomic rollback, and real pg_dump/pg_restore of the disposable database, then read the restored evidence and registry using the independently retained pin and reader identity. Database backup is not backup of external pins, role passwords or signed research artifacts; restore and reconcile those independently. Use pg_dump and pg_restore matching the server's PostgreSQL major version (CI uses the service container's own utilities); do not filter errors or restore into an older server with newer restore tooling. The test restores into the same server with the original login roles retained; cross-cluster role provisioning and disaster-recovery RPO/RTO remain unqualified.

## Boundaries

The Rust/SQL projection does not replace independent Go signature and ledger validation. The governed admission role is trusted to submit only those verified bytes. A compromised schema owner or independent verifier is outside this guarantee. No executable model loading, live physical World State write, cross-cluster consensus, global WORM, automatic promotion, HSM or production release authorization. No new scientific performance claim.
