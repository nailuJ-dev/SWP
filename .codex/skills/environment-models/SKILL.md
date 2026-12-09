---
name: environment-models
description: Extend the local environmental model worker and its replay tests.
---
Read docs/architecture/MODEL_FABRIC.md. Write failing behavior tests before implementation. Preserve the fixed model allowlist, strict input schema, local-only execution, caller-declared provenance, abstention, capture-before-response, quotas and same-binary replay. Never present uncalibrated outputs as probabilities. Do not silently write results to World State or permit arbitrary model loading. Run Go race tests, vet, real binary restart E2E, Rust gate and gateway E2E; report unexecuted gates.
