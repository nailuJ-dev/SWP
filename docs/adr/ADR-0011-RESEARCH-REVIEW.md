# ADR-0011 — read-only signed review bridge
Status: accepted for dev.5; production integration deferred.

Decision: keep research grading and keys out of the Rust data plane. Bind review to signed receipt, frozen candidate, policy, externally pinned latest ledger head and distinct reviewer public key. Preserve the historical authorization serialization; introduce default bounded admission windows and explicit legacy consumption override. Do not create a production promotion endpoint or introduce new runtime dependencies. Display imported projections as unverified, independently of CLI validation.

Trade-offs: offline review avoids extending an unqualified Rust/PostGIS trust boundary, but is not an authoritative workflow or tenant-scoped model registry. Current public datasets are not confirmatory. The independent reviewer key proves possession, not human identity or approval rights in production. Clock, key custody, external pins and local ledger atomicity remain assumptions. No actual World Graph write. See `docs/architecture/EVOLUTION_REVIEW.md`.
