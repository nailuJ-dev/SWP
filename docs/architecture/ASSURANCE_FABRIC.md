# Assurance Fabric — v0.5

## Principle
Probabilistic intelligence is permitted to propose and rank. Deterministic assurance decides whether a typed operation is allowed to proceed and records the external evidence required for later audit.

## Pipeline
`GeoDSL -> ExecutionPlan -> PolicySet -> preflight verifiers -> execution -> Confidence Engine -> postflight verifiers -> sealed DecisionEnvelope -> append-only store`.

## Policy-as-Code
The default policy is versioned in `policies/default-assurance-policy.json`. READ and ANALYZE are permitted. EXPORT, MUTATE and CRITICAL require explicit human confirmation. A malformed policy document fails closed.

## Confidence
v0.5 provides a conservative deterministic baseline calibrator with interval, evidence quality, OOD risk and abstention. It is an interface boundary for future conformal/domain calibrators, not a claim that raw model scores are statistically calibrated by default.

## Reproducibility
R0-R4 are explicit. v0.5 geo decisions target R3: inputs, plan, tools, outputs, policies, verifiers and software references are recorded. v0.6 Replay is responsible for R4 isolated deterministic operational replay.

## Storage
Decision envelopes and normalized evidence links are append-only in PostgreSQL. Database triggers reject UPDATE and DELETE on the v0.5 assurance audit tables.
