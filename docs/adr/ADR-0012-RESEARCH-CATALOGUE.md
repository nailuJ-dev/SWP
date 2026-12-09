# ADR-0012 — Operator-pinned research catalogue, no production mutations
Status: accepted for dev.6; release gate pending.

Context: the signed review is already verified in Go; adding an unqualified writable Rust/PostGIS import or cross-language canonical signature implementation would expand the attack surface before baseline compilation. Decision: use a local operator import to reverify full evidence, materialize immutable canonical snapshots per tenant, and expose an optional read-only Rust endpoint that requires a separately approved exact-byte pin. Go is confined to the research/import lane; Rust remains production gateway. Model and graph projections are research-only and never overwrite observations or the production registry.

Consequences: simple reproducible transfer, minimal dependencies, no new SQL migrations; operator must serialize publishing and retain independent pins and historical proof bundles. Snapshot capacity and single-cell auth are explicit. Distributed transactional persistence, governed supersession, OIDC/RLS and true Model/World Graph integration are deferred until compilation and integration gates pass. No automatic activation.
