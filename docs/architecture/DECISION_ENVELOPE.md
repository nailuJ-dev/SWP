# DecisionEnvelope — v0.5

`DecisionEnvelope` is the immutable audit unit for a production decision.

## Contents
It captures the tenant, request and its digest, two temporal clocks, typed execution plan, risk, evidence references, claims, tool records, policy outcome, deterministic verifier results, confidence/abstention report, final output, human actions, software references and reproducibility level.

## Integrity
The envelope is serialized with its digest field empty, SHA-256 hashed, then sealed with that digest. Repositories verify the digest on put and get. Duplicate decision IDs are rejected.

## Reproducibility levels
- R0: insufficient provenance for replay.
- R1: inputs and versions retained.
- R2: external outputs retained.
- R3: environment-relevant request/plan/tool/output/policy/verifier/software records retained.
- R4: isolated deterministic operational replay. Implemented in v0.6.

## Evidence Graph
Each envelope contains evidence references. PostgreSQL additionally normalizes these links in `decision_evidence_links`, allowing traversal from decision → evidence → world/document/tool result without rewriting the immutable envelope.
