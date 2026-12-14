# Security Policy

- No customer-data egress by default.
- Tenant ID is mandatory for data-plane API requests.
- PostgreSQL repository queries are tenant-scoped.
- Evolution/Research workloads are outside the production trust boundary.
- Report security issues privately; do not open public issues containing secrets or customer data.

## Agentic Geo / voice security
- The Map Agent has no shell or direct database credentials; it operates through typed repository/tool interfaces.
- GeoDSL is parsed, type/semantic checked, risk classified and capability checked before execution.
- v0.4 has no EXPORT/MUTATE/CRITICAL executable tools.
- Voice transcripts below the configured confidence threshold require explicit confirmation.
- Browser/cloud speech recognition is disabled by default because it may cause unapproved data egress; deploy an approved local/edge SpeechToText adapter instead.

## v0.5 Assurance security
- `DecisionEnvelope` records are cryptographically digested and verified before storage/read.
- PostgreSQL assurance records are append-only; UPDATE/DELETE is rejected by database triggers.
- High-risk confirmation must carry `x-swp-actor`; an unattributed `confirmed=true` request is rejected.
- Policy evaluation and deterministic verification happen before the typed Map Agent is allowed to execute.
- No assurance crate may execute shell commands or receive production shell capabilities.
- The baseline confidence engine is conservative and can abstain; low confidence must never be silently upgraded to certainty.
- Reasoning compliance records contain evidence, tools, policy and verifier outputs only, not hidden/private reasoning traces.

## Identity boundary note
`x-swp-tenant` and `x-swp-actor` are application context headers in the current scaffold, not authentication mechanisms. A production deployment must derive or overwrite them at a trusted authenticated gateway/workload-identity boundary; clients must not be allowed to self-assert tenant or actor identity.

## v0.5.1 correction

Use a separate trust cell per customer and classification domain until ACL/RLS/OIDC are implemented. The dev database role is not suitable for production. See `docs/security/AUDIT_V0.5.1.md` for findings, limitations and release blockers. No high-risk action is enabled; caller acknowledgements do not establish human approval. A digest is not a signature. External sources require explicit enablement and independently enforced network restrictions.

## v0.6 captures and replay
Captured read rows (including excluded rows), documents and normalized feed batches are sensitive customer data. Store them only inside the customer trust domain, on encrypted storage with restricted DB role and filesystem permissions. No full capture export via normal API. Current operator policy is checked for replay/compare and scope derives from cell credentials. The connector archive requires a private directory; use a customer-controlled parent, a separate volume per cell, quota, backup and retention policies. A hash is not a signature and append-only triggers do not protect against a privileged database owner. The prototype has no audited retention/deletion workflow or individual OIDC identities yet. Do not expose to untrusted networks.

## v0.7 optional model worker
See `docs/architecture/MODEL_FABRIC.md`. Worker is local-only, disabled by default at API, separate credential, private archive; do not expose port 8091. No externally supplied model code or network destinations. Deployment requires private/encrypted volume, dedicated process identity, egress controls and qualified authentication. A digest is not a signature; local privileged actors can rewrite records. Single process per archive. No raw-capture retrieval route; no automatic retention deletion. Do not use for critical decisions.

## v0.9 research lane
The standalone research worker accepts bounded local datasets and typed candidates only. Run under a dedicated identity without production secrets, network or mounts. Local exclusive report files are not WORM. See `docs/security/AUDIT_V0.9_DEV1.md`; release gate closed.

## v0.9-dev.2 qualification boundary
Use the separate `prepare`, `freeze`, `grade` invocations and mount restrictions in `tests/e2e/run_qualification_docker.sh`. The custodian pins the frozen artifact digest through a trusted channel. Do not expose private fixtures or credentials to selection jobs. Local process tests do not prove OS isolation; Docker gate is pending. No one-shot signing, WORM or genuine confidential holdout is yet implemented. Public fixture grading never authorizes deployment. See `docs/architecture/EVOLUTION_QUALIFICATION.md`.

## v0.9-dev.4 trusted research
Ed25519 authenticates role-key possession and evidence integrity; not scientific correctness or environment attestation. One authoritative operator-controlled ledger per epoch; external active policy/head pins are mandatory. No HSM, global revocation, expiry, WORM, distributed one-shot or qualified crash recovery. Public fixtures only. Keep keys, dataset digests and private grades in the customer trust domain. See `docs/architecture/EVOLUTION_TRUST.md` and `docs/releases/V0.9_DEV4_ACTUAL_VERIFICATION.md`.

## v0.9-dev.5
See `docs/security/AUDIT_V0.9_DEV5.md`. Signed validity windows are admission-time checks, not trusted timestamping or remote revocation. Reviews require an independent pinned reviewer key and cannot promote. Browser review imports are unverified and read-only.

## dev.6 research catalogue boundary
Only an independent operator may import full signed research evidence into a private, scoped catalogue. The optional Rust endpoint serves a startup-pinned snapshot read-only; it never receives research keys, writes World State or activates a model. The scope and pin come from trusted deployment configuration, never the request. Local exclusive publication is not WORM or cross-copy CAS. Keep the approved pin and signed source evidence outside the research lane, use a read-only mount, and do not commit real catalogues. See `docs/security/AUDIT_V0.9_DEV6.md`.

## RC2 transactional catalogue candidate

The operator command `swp-catalogue-admin` accepts only trusted, independently verified and pinned snapshots. It is not a signature verifier or an HTTP endpoint. Provision distinct database roles for admission and API reads as described in [ADR-0014](docs/adr/ADR-0014-TRANSACTIONAL-CATALOGUE.md). External head pins remain mandatory; stale database heads refuse reads. Snapshot/head constraints do not defend against a malicious schema owner or compromised independent verifier. Full RLS, live revocation, executable model lifecycle and backup/restore qualification remain outstanding. Do not treat this candidate as production-authorized.

## RC2 governed research registry

See [ADR-0015](docs/adr/ADR-0015-GOVERNED-RESEARCH-REGISTRY.md). Migration 0007 adds catalogue-specific RLS and separate reader/admitter/governor grants, immutable projections, prospective revocation and bounded registry reads. Do not use the development owner fallback outside disposable environments. Historical catalogue bytes do not convey live authorization. The current registry exposes revocation status; all models remain research-only. The schema owner and independent verifier remain trusted. Full application RLS, executable artifact lifecycle and cross-cluster disaster recovery are not established by this slice.

## Governed model evidence and strict catalogue credentials

Migration 0008 removes the implicit catalogue owner fallback and enforces scoped login identities at startup. The model evidence gateway has a distinct restricted PostgreSQL login; it links only replayed, pinned environmental receipts to existing historical revisions, not physical observations. Protect the gateway credential as a trusted service principal; SQL does not independently verify HTTP replay. See [ADR-0016](docs/adr/ADR-0016-MODEL-EVIDENCE.md). No global platform RLS or remote attestation claim.

## World runtime and historical model context

Migration 0009 adds tenant-specific runtime RLS across World/Knowledge/Assurance tables and a close-only world revision trigger. Set SWP_REQUIRE_SCOPED_WORLD_DB=true with a dedicated login as specified in [ADR-0017](docs/adr/ADR-0017-SCOPED-WORLD-CONTEXT.md). Development owner mode remains non-production. Model context stores exact receipt bytes and validates their scope and digest without asserting scientific correctness. No global user IAM or hostile shared-database claim.
