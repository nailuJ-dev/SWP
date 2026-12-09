# Agentic Geo Skill

Use this skill for GeoDSL, Map Agent, tool-registry, capability, risk, preview/execute, and voice-to-map work.

Non-negotiable rules:
1. Never add a production shell-execution tool.
2. Natural-language or voice commands never directly call database/system APIs.
3. Add new GeoDSL operations through AST + semantic validation + canonical serialization.
4. Every executable tool declares capability, risk, and read-only/write semantics.
5. Add a failing test for unknown/invalid input before implementation.
6. Preserve tenant isolation and bitemporal query semantics.
7. Voice confidence below policy threshold requires confirmation.
8. Any future EXPORT/MUTATE/CRITICAL operation must be gated; do not downgrade risk to avoid confirmation.
