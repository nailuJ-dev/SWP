CREATE TABLE IF NOT EXISTS knowledge_documents (
 document_id uuid PRIMARY KEY, tenant_id text NOT NULL, source_id text NOT NULL, title text NOT NULL,
 media_type text NOT NULL, classification text NOT NULL, sha256 text NOT NULL, metadata jsonb NOT NULL DEFAULT '{}'::jsonb,
 ingested_at timestamptz NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS knowledge_docs_tenant_hash_idx ON knowledge_documents(tenant_id,sha256);
CREATE TABLE IF NOT EXISTS knowledge_chunks (
 chunk_id uuid PRIMARY KEY, tenant_id text NOT NULL, document_id uuid NOT NULL REFERENCES knowledge_documents(document_id) ON DELETE CASCADE,
 ordinal integer NOT NULL, text text NOT NULL, token_estimate integer NOT NULL, embedding real[], UNIQUE(tenant_id,document_id,ordinal)
);
CREATE INDEX IF NOT EXISTS knowledge_chunks_tenant_doc_idx ON knowledge_chunks(tenant_id,document_id);
CREATE INDEX IF NOT EXISTS knowledge_chunks_fts_idx ON knowledge_chunks USING gin(to_tsvector('simple',text));
CREATE TABLE IF NOT EXISTS knowledge_edges (
 edge_id uuid PRIMARY KEY, tenant_id text NOT NULL, subject text NOT NULL, predicate text NOT NULL, object text NOT NULL,
 document_id uuid NOT NULL REFERENCES knowledge_documents(document_id) ON DELETE CASCADE,
 chunk_id uuid NOT NULL REFERENCES knowledge_chunks(chunk_id) ON DELETE CASCADE,
 confidence real NOT NULL CHECK(confidence>=0 AND confidence<=1)
);
CREATE INDEX IF NOT EXISTS knowledge_edges_terms_idx ON knowledge_edges(tenant_id,subject,predicate,object);
CREATE TABLE IF NOT EXISTS evidence_links (
 evidence_id uuid PRIMARY KEY, tenant_id text NOT NULL, entity_id uuid NOT NULL, document_id uuid NOT NULL REFERENCES knowledge_documents(document_id) ON DELETE CASCADE,
 chunk_id uuid NOT NULL REFERENCES knowledge_chunks(chunk_id) ON DELETE CASCADE, relation text NOT NULL, confidence real NOT NULL CHECK(confidence>=0 AND confidence<=1)
);
CREATE INDEX IF NOT EXISTS evidence_entity_idx ON evidence_links(tenant_id,entity_id);
