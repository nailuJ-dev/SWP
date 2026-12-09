# Evolution Fabric — signed research review bridge (dev.5)

## Trust boundary

The Go research worker emits a portable, signed **research review**, not a production DecisionEnvelope, model-registry write, or world-state observation. It is the first read-only presentation bridge to the existing React application. Production remains Rust-first and unchanged. The application cannot approve or activate a candidate from this file.

1. Custodian prepares public data, selection freezes a candidate, custodian signs commitments and validity window.
2. Grader checks external policy and head pins, commitments and validity window immediately before reserving a local one-shot slot. Once reserved, the existing signed receipt/failure protocol applies. Expiry is an admission check, not a deadline that cancels a running evaluation.
3. Operator independently obtains trust policy digest, current ledger head and reviewer public key. An independent reviewer uses `review-create` on the latest completed public grade, exact frozen selection and pinned ledger. The CLI verifies the whole chain, signatures, grade digest and dataset/horizon commitments, then projects the evidence into a signed record. Allowed research decisions: `reject`, `defer`, `request_research`. All preserve `champion_retained` (a policy outcome, not a live model query).
4. `review-verify` verifies reviewer signature and reconstructs the exact projection from the externally anchored ledger. A review is bound to the latest head at creation; auditing an older review requires retaining an authentic corresponding ledger snapshot. Multiple research reviews can coexist; there is no authoritative single approval journal or enforced reviewer identity beyond possession of the independent key. No timestamp or legal signature claim.
5. The React viewer reads a local bounded JSON file and renders the evidence links and metrics as **unverified**. No network request, private key, authorization, upload or mutation. Browser parsing is not cryptographic verification. Do not copy private review data into public repos or shared browser environments.

## Time policy and compatibility

New `trust-authorize` defaults to an admission window of one hour from local UTC Unix time. Override with both `-not-before` and `-expires-at` (exclusive, maximum 24 hours). Invalid or expired windows fail before a slot is consumed. Historical authorization encodings are preserved through omitted zero fields, and historical receipt auditing does not expire. Consuming a legacy unbounded authorization through CLI requires `-allow-legacy-unbounded` explicitly. Trusted system time and independent pin custody are operational dependencies; there is no remote trusted time, online revocation service, cross-copy replay prevention, or WORM. Rotate the policy epoch and pin to revoke prior policy for new admissions; old ledgers remain auditable with historic pins. No external automatic revocation has been implemented.

## Commands

Run `bash tests/e2e/run_review.sh` from the repository root to reproduce the disposable public experiment, including default expiry, future/expired rejection, role separation, signature verification, tampering and no promotion. The script generates keys in a temporary private directory and removes them on exit. For actual use, provision distinct keys and external pins outside the research directory; do not rely on packaged sample pins as trust anchors.

```
swp-evolution review-create -policy POLICY -policy-pin PIN -head HEAD \
  -ledger LEDGER -frozen FROZEN -reviewer-pub REVIEWER_PUB \
  -key REVIEWER_PRIVATE -decision request_research -reason 'Independent data required' \
  -review NEW_REVIEW.json
swp-evolution review-verify -policy POLICY -policy-pin PIN -head HEAD \
  -ledger LEDGER -frozen FROZEN -reviewer-pub REVIEWER_PUB -review NEW_REVIEW.json
```

## Deferred integration

The projection is intentionally offline; no API route, tenant persistence, authenticated production registry lifecycle, real World Graph edges, actual champion query, shadow/canary or deployment path. Build, browser and container role isolation still need real qualification. Next: close remote CI gates, specify typed Rust evidence import contracts with tenant-scoped persistence and independently configured trust roots; do not permit public retrospective results to promote. Require genuinely private/forward data before any challenger can enter shadow evaluation.
