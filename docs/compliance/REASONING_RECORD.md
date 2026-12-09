# Reasoning Record Compliance Contract

A ReasoningRecord is an auditable projection of a DecisionEnvelope. It deliberately does **not** expose or store private chain-of-thought.

The compliance artifact contains only externally checkable material: claims, evidence references, typed tool executions, policy decisions, deterministic verifier results, calibrated confidence/abstention, reproducibility level, and human actions.

A claim with no linked evidence is explicitly listed under `unsupported_claim_ids`; it is never silently presented as sourced. This record supports audit and governance but does not by itself certify regulatory compliance for a deployment.
