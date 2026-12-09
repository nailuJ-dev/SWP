# Knowledge & Context Architecture

## Pipeline
Approved document source → media-type gate → deterministic UTF-8 extraction (core v0.3) or sandboxed extractor adapter → SHA-256 → chunking → deterministic entity/relation candidates → Knowledge Graph → Evidence Links → retrieval router → contextual agent.

## Retrieval policy
- `Structured`: very short lookup queries; prefer exact/metadata lookup.
- `Hybrid`: lexical + optional semantic ranking.
- `GraphAugmented`: relationship/causal/dependency questions; add graph-connected chunks.
Graph traversal is not invoked by default because cost and noise can reduce quality for simple lookups.

## Evidence discipline
Agent output is a projection of world facts + retrieved chunks + evidence IDs. Empty evidence produces an explicit unresolved warning; the agent must not fabricate maintenance instructions or source claims.
