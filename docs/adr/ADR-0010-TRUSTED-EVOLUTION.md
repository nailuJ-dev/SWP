# ADR-0010 — Separate research authority and grading signatures
Status: accepted for local development candidate, not qualified for production.

Decision: use Go standard-library Ed25519, domain-separated payloads, out-of-band policy/head pins and a bounded local append-only-by-API directory chain. Custodian authorizes exact inputs; grader signs outcomes. No secret goes to selector. Failed grades consume a slot; interrupted writes fail closed. Maintain existing Q3 algorithm and retrospective benchmarks; no new scientific claims.

Alternatives: shared HMAC cannot separate signing authority from public verification; plain digests cannot authenticate authors; a new distributed database or PKI is premature before local and CI qualification. The chosen design has local one-shot semantics, no distributed or WORM guarantee, no automatic policy freshness and no HSM. Require operator-controlled files and independent pin storage. Do not use legacy commands as trusted evidence. Next: qualify OS boundaries, durable multi-writer storage, rotation transitions and genuine confidential datasets before integrating into Model Fabric.
