from pathlib import Path
import json
import re
import sys
import tomllib

root = Path(__file__).resolve().parents[1]
required = [
    'Cargo.toml','AGENTS.md','README.md','SECURITY.md','CHANGELOG.md','.github/workflows/ci.yml',
    'crates/core-types/src/lib.rs','crates/world-state/src/lib.rs','crates/ingestion/src/lib.rs',
    'crates/persistence-postgres/src/lib.rs','crates/knowledge/src/lib.rs','crates/retrieval/src/lib.rs',
    'crates/context-agent/src/lib.rs','crates/geodsl/src/lib.rs','crates/agent-runtime/src/lib.rs',
    'crates/geo-tools/src/lib.rs','crates/map-agent/src/lib.rs','crates/voice/src/lib.rs',
    'crates/confidence/src/lib.rs','crates/policy/src/lib.rs','crates/verification/src/lib.rs','crates/assurance/src/lib.rs','crates/replay/src/lib.rs','crates/replay/tests/replay_flow.rs','crates/context-agent/tests/history.rs',
    'services/api/src/main.rs',
    'crates/persistence-postgres/tests/assurance_postgres.rs',
    'deploy/migrations/0001_world_state.sql','deploy/migrations/0002_knowledge_context.sql','deploy/migrations/0003_assurance.sql','deploy/migrations/0005_replay_context.sql',
    'policies/default-assurance-policy.json',
    'docs/architecture/KNOWLEDGE_CONTEXT.md','docs/architecture/DOCUMENT_INGESTION_SECURITY.md',
    'docs/architecture/AGENTIC_GEO.md','docs/architecture/ASSURANCE_FABRIC.md','docs/architecture/DECISION_ENVELOPE.md',
    'docs/compliance/REASONING_RECORD.md','docs/releases/V0.5_ACTUAL_VERIFICATION.md',
    'tests/contracts/test_v03_knowledge_context.py','tests/contracts/test_v04_agentic_geo.py','tests/contracts/test_v05_assurance.py',
    '.codex/skills/agentic-geo/SKILL.md','.codex/skills/assurance/SKILL.md',
]
missing = [x for x in required if not (root/x).exists()]
if missing:
    print('MISSING', *missing, sep='\n')
    sys.exit(1)

with (root/'Cargo.toml').open('rb') as fh:
    cargo = tomllib.load(fh)
json.loads((root/'web/package.json').read_text())
policy_doc = json.loads((root/'policies/default-assurance-policy.json').read_text())
workspace_members = set(cargo['workspace']['members'])
required_members = {
    'crates/geodsl','crates/agent-runtime','crates/geo-tools','crates/map-agent','crates/voice',
    'crates/confidence','crates/policy','crates/verification','crates/assurance','crates/replay','services/api'
}
if not required_members.issubset(workspace_members):
    print('MISSING WORKSPACE MEMBERS', sorted(required_members-workspace_members))
    sys.exit(1)
if cargo['workspace']['package']['version'] != '0.9.0-rc.1-pre.2':
    print('WORKSPACE VERSION IS NOT 0.9.0-rc.1-pre.2')
    sys.exit(1)
if not policy_doc.get('version') or not policy_doc.get('rules'):
    print('INVALID DEFAULT POLICY')
    sys.exit(1)

# Parse every Cargo manifest and ensure each local path dependency resolves.
for manifest in root.rglob('Cargo.toml'):
    with manifest.open('rb') as fh:
        parsed = tomllib.load(fh)
    for section in ('dependencies','dev-dependencies','build-dependencies'):
        for name, spec in parsed.get(section, {}).items():
            if isinstance(spec, dict) and 'path' in spec:
                target = (manifest.parent/spec['path']).resolve()
                if not (target/'Cargo.toml').exists():
                    print(f'BROKEN LOCAL DEPENDENCY {manifest.relative_to(root)}: {name} -> {target}')
                    sys.exit(1)

texts = {p:(root/p).read_text() for p in [
    'crates/knowledge/src/lib.rs','crates/retrieval/src/lib.rs','crates/context-agent/src/lib.rs',
    'crates/geodsl/src/lib.rs','crates/agent-runtime/src/lib.rs','crates/geo-tools/src/lib.rs',
    'crates/map-agent/src/lib.rs','crates/voice/src/lib.rs','crates/confidence/src/lib.rs',
    'crates/policy/src/lib.rs','crates/verification/src/lib.rs','crates/assurance/src/lib.rs',
    'crates/persistence-postgres/src/lib.rs','services/api/src/main.rs',
    'deploy/migrations/0002_knowledge_context.sql','deploy/migrations/0003_assurance.sql',
    'AGENTS.md','web/src/main.jsx','.github/workflows/ci.yml',
]}
api = texts['services/api/src/main.rs']
assurance = texts['crates/assurance/src/lib.rs']
geo_body = api.split('async fn geo_execute(', 1)[1].split('async fn voice_intent(', 1)[0]
preflight = re.search(r'\bpreflight_http\s*\(', geo_body)
execution = re.search(r'\bmap_agent\s*\.\s*execute\s*\(', geo_body)
checks = {
    # inherited world / knowledge / agentic invariants
    'bitemporal inherited': 'known_at' in api and 'valid_at' in api,
    'entity history': 'entity_history' in (root/'crates/world-state/src/lib.rs').read_text() and 'entity_history' in texts['crates/persistence-postgres/src/lib.rs'],
    'content hashing': 'sha256_hex' in texts['crates/knowledge/src/lib.rs'],
    'fail closed binary': 'approved extractor adapter' in texts['crates/knowledge/src/lib.rs'],
    'knowledge graph': 'KnowledgeEdge' in texts['crates/knowledge/src/lib.rs'],
    'evidence graph inherited': 'EvidenceLink' in texts['crates/knowledge/src/lib.rs'],
    'adaptive graph rag': 'GraphAugmented' in texts['crates/retrieval/src/lib.rs'],
    'citations': 'Citation' in texts['crates/context-agent/src/lib.rs'],
    'no private cot principle': 'private chain-of-thought' in texts['AGENTS.md'],
    'postgres fts': "to_tsvector('simple',text)" in texts['deploy/migrations/0002_knowledge_context.sql'],
    'postgres knowledge persistence': 'PostgresKnowledgeRepository' in texts['crates/persistence-postgres/src/lib.rs'],
    'typed geodsl': 'pub fn compile' in texts['crates/geodsl/src/lib.rs'] and 'pub fn canonical' in texts['crates/geodsl/src/lib.rs'],
    'agent budgets': 'max_steps' in texts['crates/agent-runtime/src/lib.rs'] and 'max_wall_time_ms' in texts['crates/agent-runtime/src/lib.rs'],
    'typed tool registry': all(t in texts['crates/geo-tools/src/lib.rs'] for t in ['geo.find_entities','geo.entity_history','geo.display']),
    'no map agent database': 'sqlx' not in texts['crates/map-agent/src/lib.rs'] and 'PgPool' not in texts['crates/map-agent/src/lib.rs'],
    'voice confidence gate': 'DEFAULT_CONFIDENCE_THRESHOLD' in texts['crates/voice/src/lib.rs'] and 'confirmation_required' in texts['crates/voice/src/lib.rs'],
    # v0.5 assurance invariants
    'confidence raw separate from calibrated': 'raw_probability' in texts['crates/confidence/src/lib.rs'] and 'calibrated_confidence' in texts['crates/confidence/src/lib.rs'],
    'confidence abstention': 'abstain' in texts['crates/confidence/src/lib.rs'] and 'ood_risk' in texts['crates/confidence/src/lib.rs'],
    'versioned policy': 'policy_version' in texts['crates/policy/src/lib.rs'] and policy_doc.get('version') == '2026-09-08.v1',
    'high risk human gate': all(any(r.get('risk_at_least') == risk and r.get('effect') == 'require_human' for r in policy_doc['rules']) for risk in ['export','mutate','critical']),
    'composable verification': 'CompositeVerifier' in texts['crates/verification/src/lib.rs'] and 'VerificationStatus' in texts['crates/verification/src/lib.rs'],
    'plan fail dominates': 'VerificationStatus::Fail' in texts['crates/verification/src/lib.rs'],
    'immutable decision duplicate rejection': 'DuplicateDecision' in assurance and 'contains_key' in assurance,
    'decision digest verification': 'verify_digest' in assurance and 'InvalidDigest' in assurance,
    'explicit reproducibility': all(x in assurance for x in ['R0','R1','R2','R3','R4']),
    'reasoning projection evidence based': 'ReasoningRecord' in assurance and 'unsupported_claim_ids' in assurance,
    'no private reasoning field': 'chain_of_thought' not in assurance,
    'append only SQL triggers': 'BEFORE UPDATE OR DELETE ON decision_envelopes' in texts['deploy/migrations/0003_assurance.sql'] and 'swp_reject_audit_mutation' in texts['deploy/migrations/0003_assurance.sql'],
    'normalized decision evidence': 'decision_evidence_links' in texts['deploy/migrations/0003_assurance.sql'],
    'postgres decision tenant scope': 'PostgresDecisionRepository' in texts['crates/persistence-postgres/src/lib.rs'] and 'WHERE tenant_id=$1 AND decision_id=$2' in texts['crates/persistence-postgres/src/lib.rs'],
    'postgres decision digest check': 'envelope.verify_digest()' in texts['crates/persistence-postgres/src/lib.rs'],
    'assurance routes': all(r in api for r in ['/api/v1/assurance/evaluate','/api/v1/decisions/{id}','/api/v1/decisions/{id}/reasoning']),
    'geo execute preflight ordering': bool(preflight and execution and preflight.start() < execution.start()),
    'attributed confirmation': 'x-swp-actor' in api and 'confirmed=true' in api,
    'decision persisted after execution': bool(re.search(r'\bstate\s*\.\s*decisions\s*\.\s*put\s*\(', geo_body)) and 'DecisionEnvelope' in api,
    'ui assurance audit': 'Decision ID' in texts['web/src/main.jsx'] and 'envelopeDigest' in texts['web/src/main.jsx'] and 'assurance' in texts['web/src/main.jsx'],
    'ci applies assurance migration': '0003_assurance.sql' in texts['.github/workflows/ci.yml'],
}

replay_src=(root/'crates/replay/src/lib.rs').read_text()
context_src=(root/'crates/context-agent/src/lib.rs').read_text()
checks.update({
    'replay uses frozen reads': 'FrozenWorld' in replay_src and 'pending.pop_front()' in replay_src,
    'replay rejects missing and extra reads': 'pending.front()' in replay_src and 'pending.lock()' in replay_src,
    'replay no transport or database': all(x not in replay_src for x in ['reqwest','sqlx','std::net','std::process','Command::new']),
    'r2 bound to capture': 'replay_trace: Some(trace)' in api and 'ReproducibilityLevel::R2' in api,
    'historic context bounded and scoped': bool(re.search(r'\blinked_at\s*>\s*known_at\b', context_src)) and bool(re.search(r'\bingested_at\s*>\s*known_at\b', context_src)) and 'MAX_CAPTURE_BYTES' in context_src,
    'snapshot routes': '/api/v1/time-machine/snapshots/{id}/replay' in api,
    'sealed bytes postgres': 'sealed_bytes' in texts['crates/persistence-postgres/src/lib.rs'],
    'ci applies replay migration': '0005_replay_context.sql' in texts['.github/workflows/ci.yml'],
    'connector archive': (root/'connectors/publicfeeds/archive.go').is_file(),
})

# Assurance/agent runtime must not gain process execution primitives.
for p in ['crates/agent-runtime/src/lib.rs','crates/geo-tools/src/lib.rs','crates/map-agent/src/lib.rs','crates/voice/src/lib.rs','crates/confidence/src/lib.rs','crates/policy/src/lib.rs','crates/verification/src/lib.rs','crates/assurance/src/lib.rs']:
    text = texts[p]
    checks[f'no arbitrary process: {p}'] = 'std::process' not in text and 'Command::new' not in text
    checks[f'no unsafe block: {p}'] = re.search(r'\bunsafe\s*\{', text) is None

bad = [k for k,v in checks.items() if not v]
if bad:
    print('FAILED CHECKS', *bad, sep='\n')
    sys.exit(1)

# Catch duplicate derive attributes and explicit production placeholders.
for src in list(root.glob('crates/*/src/*.rs')) + list(root.glob('services/*/src/*.rs')):
    text = src.read_text()
    if re.search(r'#\[derive\([^\n]+\)\]\s*#\[derive\(', text):
        print('DUPLICATE DERIVE ATTRIBUTES', src.relative_to(root)); sys.exit(1)
    for forbidden in ('todo!(', 'unimplemented!('):
        if forbidden in text:
            print('FORBIDDEN PRODUCTION PLACEHOLDER', forbidden, src.relative_to(root)); sys.exit(1)

print(f'VERIFICATION OK — {len(required)} required artifacts, {len(checks)} invariants, {len(list(root.rglob("Cargo.toml")))} Cargo manifests')
