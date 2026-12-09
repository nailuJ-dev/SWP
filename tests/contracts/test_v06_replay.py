from pathlib import Path
import unittest
import re
ROOT=Path(__file__).resolve().parents[2]
class ReplayContracts(unittest.TestCase):
 def read(self,p):return (ROOT/p).read_text()
 def test_no_live_replay_dependencies(self):
  s=self.read('crates/replay/src/lib.rs');self.assertIn('FrozenWorld',s);self.assertIn('pending.pop_front()',s)
  for forbidden in ('sqlx','reqwest','std::net','std::process','Command::new'):self.assertNotIn(forbidden,s)
 def test_capture_before_persistence(self):
  s=self.read('services/api/src/main.rs').split('async fn geo_execute(')[1].split('async fn voice_intent(')[0]
  capture=re.search(r'\brecorder\s*\.\s*finish\s*\(',s)
  persist=re.search(r'\bstate\s*\.\s*decisions\s*\.\s*put\s*\(',s)
  self.assertIsNotNone(capture);self.assertIsNotNone(persist)
  self.assertLess(capture.start(),persist.start());self.assertIn('replay_trace: Some(trace)',s)
 def test_legacy_digest_layout(self):
  s=self.read('crates/assurance/src/lib.rs');self.assertIn('skip_serializing_if = "Option::is_none"',s);self.assertIn('false_r2.seal().is_err()',s)
 def test_snapshot_schema_is_append_only(self):
  s=self.read('deploy/migrations/0005_replay_context.sql');self.assertIn('BEFORE UPDATE OR DELETE ON context_snapshots',s);self.assertIn('BEFORE TRUNCATE ON context_snapshots',s);self.assertIn('sealed_bytes bytea',s)
 def test_replay_routes_are_role_scoped(self):
  a=self.read('services/api/src/auth.rs');self.assertIn('path.ends_with("/replay")',a);self.assertIn('is_read && read',a);self.assertIn('path.ends_with("/capture")',a)
 def test_e2e_includes_restart(self):
  self.assertIn('verify_restart.py',self.read('.github/workflows/ci.yml'));self.assertIn('document_count',self.read('tests/e2e/test_http.py'))
 def test_live_connectors_archive_required(self):
  self.assertIn('! *pull',self.read('connectors/publicfeeds/main.go').replace('!*pull','! *pull'));self.assertIn('*archiveDir == ""',self.read('connectors/publicfeeds/main.go'))
if __name__=='__main__':unittest.main()
