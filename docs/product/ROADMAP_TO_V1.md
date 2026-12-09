# Roadmap to v1
- v0.1 Foundation
- v0.2 World State: bitemporal entities/events/relations, sources, GeoJSON, PostGIS, timeline
- v0.3 Knowledge & Context: sovereign document ingestion, Knowledge/Evidence Graph, hybrid retrieval, adaptive GraphRAG, contextual documentation agent
- v0.4 Agentic Geo: GeoDSL + voice-to-map + typed map tools
- v0.5 Assurance: DecisionEnvelope + policy + confidence + deterministic verification
- v0.6 Replay: Time Machine + isolated replay
- v0.7 Multimodal intelligence
- v0.8 World models + active sensing
- v0.9 Evolution Fabric
- v0.10 Sovereign scale/hardening
- v1.0 Production packs


## v0.3 exit criteria
An operator selecting an entity can obtain current bitemporal world facts plus relevant documentation/evidence with explicit citations. Relationship-heavy questions route to graph augmentation; simple lookups avoid unnecessary GraphRAG. Unsupported binary document formats fail closed and require approved extractor adapters.


## v0.5 exit criteria
A typed geo execution is policy-evaluated and deterministically verified before execution; after execution it produces calibrated confidence/abstention, evidence/tool records, a sealed immutable DecisionEnvelope and an audit-safe ReasoningRecord. Durable decision reads are tenant-scoped, and audit rows are append-only.

## v0.9 status
Dev.1 executable research slice delivered; see `docs/releases/V0.9_NEXT_SLICE.md` and `docs/releases/V0.9_REQUIREMENTS_MATRIX.md`. No production release until all mandatory gates are qualified.
