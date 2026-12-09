import unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
class Contracts(unittest.TestCase):
 def test_bitemporal_schema(self):
  s=(ROOT/'deploy/migrations/0001_world_state.sql').read_text();
  for x in ['valid_from','valid_to','system_from','system_to']: self.assertIn(x,s)
 def test_api_exposes_two_clocks(self):
  s=(ROOT/'services/api/src/main.rs').read_text();self.assertIn('valid_at',s);self.assertIn('known_at',s)
 def test_postgres_upsert_is_transactional(self):
  s=(ROOT/'crates/persistence-postgres/src/lib.rs').read_text()
  body=s.split('async fn upsert_entity_revisions(',1)[1].split('async fn entity_at(',1)[0]
  self.assertRegex(body,r'\.begin\(\)\s*\.\s*await')
  self.assertRegex(body,r'\btx\s*\.\s*commit\(\)\s*\.\s*await')
 def test_tenant_header_required(self): self.assertIn('x-swp-tenant',(ROOT/'services/api/src/main.rs').read_text())
 def test_source_registry_is_persisted(self):
  s=(ROOT/'services/api/src/main.rs').read_text();self.assertIn('put_source',s);self.assertIn('status\":\"stored',s.replace(' ',''))
 def test_geojson_requires_stable_id(self): self.assertIn('MissingStableId',(ROOT/'crates/ingestion/src/lib.rs').read_text())
if __name__=='__main__': unittest.main()
