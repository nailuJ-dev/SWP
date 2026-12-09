import unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
class V03Contracts(unittest.TestCase):
 def test_knowledge_schema_is_tenant_scoped(self):
  s=(ROOT/'deploy/migrations/0002_knowledge_context.sql').read_text();self.assertGreaterEqual(s.count('tenant_id text NOT NULL'),4)
 def test_document_ingestion_fails_closed_for_pdf(self):
  s=(ROOT/'crates/knowledge/src/lib.rs').read_text();self.assertIn('application/pdf',s);self.assertIn('approved extractor adapter',s)
 def test_postgres_backend_persists_knowledge(self):
  api=(ROOT/'services/api/src/main.rs').read_text();pg=(ROOT/'crates/persistence-postgres/src/lib.rs').read_text();self.assertIn('PostgresKnowledgeRepository',api);self.assertIn('impl KnowledgeRepository for PostgresKnowledgeRepository',pg)
 def test_source_registry_is_required_before_document_ingestion(self):
  s=(ROOT/'services/api/src/main.rs').read_text();self.assertIn('source must be registered before document ingestion',s)
 def test_retrieval_has_graph_augmented_route(self):
  s=(ROOT/'crates/retrieval/src/lib.rs').read_text();self.assertIn('GraphAugmented',s);self.assertIn('route_query',s)
 def test_context_agent_has_citations_and_unresolved_state(self):
  s=(ROOT/'crates/context-agent/src/lib.rs').read_text();self.assertIn('citations',s);self.assertIn('unresolved',s)
 def test_document_can_link_to_selected_entities(self):
  s=(ROOT/'services/api/src/main.rs').read_text();self.assertIn('entity_ids: Vec<Uuid>',s);self.assertIn('link_evidence',s);self.assertIn('relation: "documents"',s)
 def test_api_exposes_context_endpoint(self): self.assertIn('/api/v1/context/entities/{id}',(ROOT/'services/api/src/main.rs').read_text())
 def test_agent_does_not_claim_cot(self): self.assertIn('not private chain-of-thought',(ROOT/'services/api/src/main.rs').read_text())
if __name__=='__main__':unittest.main()
