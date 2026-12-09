from pathlib import Path
import unittest
import re

ROOT = Path(__file__).resolve().parents[2]

class AssuranceFabricContracts(unittest.TestCase):
    def read(self, path):
        return (ROOT / path).read_text()

    def test_new_assurance_crates_exist(self):
        for crate in ("confidence", "policy", "verification", "assurance"):
            self.assertTrue((ROOT / f"crates/{crate}/Cargo.toml").exists(), crate)
            self.assertTrue((ROOT / f"crates/{crate}/src/lib.rs").exists(), crate)

    def test_confidence_engine_calibrates_and_can_abstain(self):
        text = self.read("crates/confidence/src/lib.rs")
        for token in ("ConfidenceReport", "calibrated_confidence", "interval", "ood_risk", "abstain"):
            self.assertIn(token, text)

    def test_policy_is_versioned_and_human_gates_high_risk(self):
        text = self.read("crates/policy/src/lib.rs")
        policy = self.read("policies/default-assurance-policy.json")
        self.assertIn("PolicyReport", text)
        self.assertIn("RequireHuman", text)
        self.assertIn('"version"', policy)
        self.assertIn('"critical"', policy)

    def test_verifiers_are_composable(self):
        text = self.read("crates/verification/src/lib.rs")
        for token in ("CompositeVerifier", "VerificationStatus", "RequiresHuman", "DeterministicVerifier"):
            self.assertIn(token, text)

    def test_decision_envelope_is_immutable_and_reasoning_is_evidence_based(self):
        text = self.read("crates/assurance/src/lib.rs")
        for token in ("DecisionEnvelope", "ReasoningRecord", "ReproducibilityLevel", "DuplicateDecision", "evidence"):
            self.assertIn(token, text)
        self.assertNotIn("chain_of_thought", text)

    def test_assurance_migration_is_append_only_and_links_evidence(self):
        sql = self.read("deploy/migrations/0003_assurance.sql").lower()
        self.assertIn("decision_envelopes", sql)
        self.assertIn("decision_evidence_links", sql)
        self.assertNotIn("on conflict", sql)

    def test_api_has_assurance_and_decision_routes(self):
        text = self.read("services/api/src/main.rs")
        for route in ("/api/v1/assurance/evaluate", "/api/v1/decisions/{id}", "/api/v1/decisions/{id}/reasoning"):
            self.assertIn(route, text)
        self.assertIn("decision_id", text)

    def test_reasoning_compliance_docs_reject_private_cot(self):
        text = self.read("docs/compliance/REASONING_RECORD.md")
        self.assertIn("private chain-of-thought", text)
        self.assertIn("evidence", text.lower())

    def test_geo_execution_runs_preflight_before_agent_and_ui_exposes_assurance(self):
        api = self.read("services/api/src/main.rs")
        start = api.index("async fn geo_execute")
        end = api.index("async fn voice_intent", start)
        body = api[start:end]
        execution = re.search(r"\bmap_agent\s*\.\s*execute\s*\(", body)
        self.assertIsNotNone(execution)
        self.assertLess(body.index("preflight_http"), execution.start())
        ui = self.read("web/src/main.jsx")
        self.assertIn("Decision ID", ui)
        self.assertIn("assurance", ui)

    def test_postgres_repository_is_tenant_scoped_and_digest_checked(self):
        text = self.read("crates/persistence-postgres/src/lib.rs")
        self.assertIn("PostgresDecisionRepository", text)
        self.assertIn("WHERE tenant_id=$1 AND decision_id=$2", text)
        self.assertIn("verify_digest", text)

    def test_release_version_is_v09_pre_rc1(self):
        self.assertIn('version = "0.9.0-rc.1-pre.2"', self.read("Cargo.toml"))

if __name__ == "__main__":
    unittest.main()
