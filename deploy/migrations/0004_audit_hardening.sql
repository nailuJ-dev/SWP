-- Migration fails on inconsistent legacy data; take backup and repair with an audited procedure.
CREATE EXTENSION IF NOT EXISTS btree_gist;
ALTER TABLE world_entity_revisions ADD CONSTRAINT swp_no_bitemporal_overlap EXCLUDE USING gist (
 tenant_id WITH =, entity_id WITH =,
 tstzrange(valid_from,valid_to,'[)') WITH &&, tstzrange(system_from,system_to,'[)') WITH &&
);
ALTER TABLE world_entity_revisions ADD CONSTRAINT swp_revision_source_fk FOREIGN KEY (tenant_id,source_id) REFERENCES sources(tenant_id,source_id);
ALTER TABLE knowledge_documents ADD CONSTRAINT swp_document_source_fk FOREIGN KEY (tenant_id,source_id) REFERENCES sources(tenant_id,source_id);
DROP INDEX IF EXISTS knowledge_docs_tenant_hash_idx;
CREATE INDEX knowledge_docs_tenant_hash_idx ON knowledge_documents(tenant_id,sha256);
ALTER TABLE knowledge_documents ADD CONSTRAINT swp_doc_tenant_unique UNIQUE (tenant_id,document_id);
ALTER TABLE knowledge_chunks ADD CONSTRAINT swp_chunk_parent_unique UNIQUE (tenant_id,document_id,chunk_id);
ALTER TABLE knowledge_chunks ADD CONSTRAINT swp_chunk_doc_fk FOREIGN KEY (tenant_id,document_id) REFERENCES knowledge_documents(tenant_id,document_id);
ALTER TABLE knowledge_edges ADD CONSTRAINT swp_edge_chunk_fk FOREIGN KEY (tenant_id,document_id,chunk_id) REFERENCES knowledge_chunks(tenant_id,document_id,chunk_id);
ALTER TABLE evidence_links ADD CONSTRAINT swp_evidence_chunk_fk FOREIGN KEY (tenant_id,document_id,chunk_id) REFERENCES knowledge_chunks(tenant_id,document_id,chunk_id);
-- Legacy link creation time was not recorded: use migration time, never pretend earlier knowledge.
ALTER TABLE evidence_links ADD COLUMN linked_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE evidence_links ADD CONSTRAINT swp_evidence_unique UNIQUE (tenant_id,entity_id,document_id,chunk_id,relation);
CREATE TRIGGER decision_envelopes_no_truncate BEFORE TRUNCATE ON decision_envelopes FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation();
CREATE TRIGGER decision_evidence_no_truncate BEFORE TRUNCATE ON decision_evidence_links FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation();
