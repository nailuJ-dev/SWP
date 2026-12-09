# Agentic Geo Architecture — v0.4

## Boundary

Agentic Geo converts text, voice transcripts, or explicit UI actions into **typed GeoDSL**. An LLM may later be used as an intent proposer, but it is never an execution authority and never receives arbitrary database, shell, or infrastructure access.

```text
text / voice / UI
       ↓
intent proposal
       ↓
typed GeoDSL
       ↓
parser + AST
       ↓
semantic validation
       ↓
capability + risk gate
       ↓
ExecutionPlan
       ↓
preview / confirmation when required
       ↓
typed ToolRegistry
       ↓
WorldRepository / approved adapters
```

## GeoDSL

v0.4 intentionally exposes a bounded read/analysis grammar: `FIND`, `WHERE`, `WITHIN`, `BETWEEN`, `INCLUDE`, `DISPLAY`, and `LIMIT`. Unknown verbs, unsupported targets, invalid time ranges, invalid bounding boxes, invalid output kinds, and excessive result limits fail closed before any tool is called.

The compiler produces a canonical representation. Recompiling canonical GeoDSL must produce the same AST and canonical string, which provides a stable audit/replay representation independent of natural-language phrasing.

## Typed tools

The v0.4 registry contains only:

- `geo.find_entities`
- `geo.entity_history`
- `geo.display`

Every tool declares a required capability, risk class, and read-only status. There is no shell tool and the Map Agent has no direct Postgres/sqlx dependency.

## Agent budgets

The Map Agent manifest declares tool allowlists, capabilities, maximum step count, wall-clock budget, and data-classification policy. The default Map Agent is limited to 8 tool steps and 5 seconds. Runtime authorization rejects an unknown tool, missing capability, step-budget violation, or missing confirmation.

## Voice-to-map

`swp-voice` defines the provider-neutral `SpeechToText` interface. The API `/api/v1/voice/intent` accepts an authorized provider's transcript plus confidence and runs the same deterministic GeoDSL compiler as text commands. Below confidence `0.80`, explicit confirmation is required.

The default UI never silently enables browser/cloud ASR because that could violate customer sovereignty. Audio transcription must be supplied by an approved local/edge provider implementing the `SpeechToText` boundary.

## Risk model

Risk classes are `READ`, `ANALYZE`, `EXPORT`, `MUTATE`, and `CRITICAL`. v0.4 exposes only READ/ANALYZE execution. The broader type system is present now so later write-capable functionality cannot be added without explicit confirmation and capability policies.

## Reproducibility

The canonical GeoDSL, parsed AST, ExecutionPlan, tool IDs, time context, tenant, and final MapResult are structured objects suitable for inclusion in the future `DecisionEnvelope`. Natural-language text is context; canonical typed intent is the replayable instruction.
