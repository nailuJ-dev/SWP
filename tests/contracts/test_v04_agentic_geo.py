import unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]

class V04Contracts(unittest.TestCase):
    def read(self, rel): return (ROOT/rel).read_text()

    def test_workspace_contains_agentic_geo_crates(self):
        cargo=self.read('Cargo.toml')
        for crate in ['crates/geodsl','crates/geo-tools','crates/agent-runtime','crates/map-agent','crates/voice']:
            self.assertIn(crate,cargo)
            self.assertTrue((ROOT/crate/'src/lib.rs').exists())

    def test_geodsl_is_typed_and_fail_closed(self):
        s=self.read('crates/geodsl/src/lib.rs')
        for token in ['enum GeoQueryTarget','enum IncludeKind','enum DisplayKind','UnknownVerb','InvalidBoundingBox','InvalidTimeWindow','canonical']:
            self.assertIn(token,s)
        self.assertIn('LIMIT_MAX',s)

    def test_agent_runtime_has_budgets_capabilities_and_risk(self):
        s=self.read('crates/agent-runtime/src/lib.rs')
        for token in ['enum RiskClass','enum Capability','max_steps','max_wall_time_ms','ConfirmationRequired','CapabilityDenied','ToolNotAllowed']:
            self.assertIn(token,s)

    def test_tool_registry_is_typed_and_has_no_shell_tool(self):
        s=self.read('crates/geo-tools/src/lib.rs')
        for token in ['geo.find_entities','geo.entity_history','geo.display','ToolRegistry','ToolSpec']:
            self.assertIn(token,s)
        self.assertNotIn('shell.exec',s)
        self.assertNotIn('Command::new',s)

    def test_map_agent_never_owns_direct_database_or_shell_access(self):
        s=self.read('crates/map-agent/src/lib.rs')
        self.assertIn('compile_preview',s)
        self.assertIn('execute',s)
        self.assertNotIn('PgPool',s)
        self.assertNotIn('sqlx',s)
        self.assertNotIn('std::process',s)

    def test_voice_policy_requires_confirmation_when_confidence_is_low(self):
        s=self.read('crates/voice/src/lib.rs')
        for token in ['trait SpeechToText','VoiceIntent','confirmation_required','DEFAULT_CONFIDENCE_THRESHOLD']:
            self.assertIn(token,s)

    def test_api_exposes_compile_preview_execute_and_voice_routes(self):
        s=self.read('services/api/src/main.rs')
        for route in ['/api/v1/geo/compile','/api/v1/geo/preview','/api/v1/geo/execute','/api/v1/voice/intent']:
            self.assertIn(route,s)

    def test_ui_has_command_preview_and_confirmation(self):
        s=self.read('web/src/main.jsx')
        for token in ['Command preview','canonical_dsl','confirmation_required','Voice']:
            self.assertIn(token,s)

    def test_docs_define_text_to_geodsl_execution_boundary(self):
        s=self.read('docs/architecture/AGENTIC_GEO.md')
        self.assertIn('typed GeoDSL',s)
        self.assertIn('LLM',s)
        self.assertIn('never',s.lower())

if __name__=='__main__': unittest.main()
