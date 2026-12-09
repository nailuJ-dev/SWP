from pathlib import Path
import unittest
ROOT=Path(__file__).resolve().parents[2]
class AuditContracts(unittest.TestCase):
 def test_auth_fail_closed(self):
  a=(ROOT/'services/api/src/auth.rs').read_text(); api=(ROOT/'services/api/src/main.rs').read_text()
  for x in ('SWP_READ_TOKEN','SWP_INGEST_TOKEN','ct_eq','StatusCode::FORBIDDEN'): self.assertIn(x,a)
  self.assertIn('middleware::from_fn_with_state(auth, auth::enforce)',api)
  self.assertIn('127.0.0.1:8080',api)
 def test_temporal_constraints(self):
  sql=(ROOT/'deploy/migrations/0004_audit_hardening.sql').read_text(); self.assertIn('EXCLUDE USING gist',sql); self.assertIn('swp_evidence_chunk_fk',sql)
  self.assertIn('pg_advisory_xact_lock',(ROOT/'crates/persistence-postgres/src/lib.rs').read_text())
 def test_honest_assurance(self):
  a=(ROOT/'services/api/src/main.rs').read_text(); self.assertIn('ReproducibilityLevel::R2',a);self.assertIn('replay_trace: Some(trace)',a);self.assertNotIn('ReproducibilityLevel::R3',a); self.assertIn('raw_unverified_observations',a)
 def test_real_e2e_in_ci(self):
  a=(ROOT/'.github/workflows/ci.yml').read_text();self.assertIn('for backend in memory postgres',a);self.assertIn('tests/e2e/test_http.py',a);self.assertIn('ON_ERROR_STOP=1',a)
 def test_connector_scope(self):
  a=(ROOT/'connectors/publicfeeds/main.go').read_text();self.assertIn('http.ErrUseLastResponse',a);self.assertIn('allow-public-pull',a);self.assertIn('io.LimitReader',a)
if __name__=='__main__':unittest.main()
