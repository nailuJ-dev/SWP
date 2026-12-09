---
name: replay-time-machine
description: Implement and validate deterministic read-boundary replay and scoped documentary snapshots.
---
Read `docs/architecture/REPLAY_TIME_MACHINE.md`. Start with a failing functional test; run it before changing behavior. Capture all repository reads in order, never substitute live data during replay. Keep tenant scope and explicit limits. Recheck current policy. Treat trace and raw archive as sensitive and never log inputs or secrets. Preserve legacy digest layout. Never assign R3/R4 without pinned full environment and proven reproduction. Test wrong arguments, missing/extra reads, cross-tenant access, late documents, DB restart, tamper and failed checkpoint. Report which commands actually ran.
