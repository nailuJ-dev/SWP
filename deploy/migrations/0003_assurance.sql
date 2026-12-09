CREATE TABLE decision_envelopes (
  tenant_id TEXT NOT NULL,
  decision_id UUID NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  reproducibility TEXT NOT NULL CHECK (reproducibility IN ('r0','r1','r2','r3','r4')),
  envelope_digest TEXT NOT NULL CHECK (length(envelope_digest) = 64),
  envelope JSONB NOT NULL,
  PRIMARY KEY (tenant_id, decision_id),
  UNIQUE (tenant_id, envelope_digest)
);

CREATE INDEX decision_envelopes_created_idx ON decision_envelopes(tenant_id, created_at DESC);

CREATE TABLE decision_evidence_links (
  tenant_id TEXT NOT NULL,
  decision_id UUID NOT NULL,
  evidence_id TEXT NOT NULL,
  evidence_kind TEXT NOT NULL,
  evidence_ref TEXT NOT NULL,
  support TEXT NOT NULL CHECK (support IN ('supports','contradicts','context')),
  confidence REAL NOT NULL CHECK (confidence >= 0 AND confidence <= 1),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, decision_id, evidence_id),
  FOREIGN KEY (tenant_id, decision_id) REFERENCES decision_envelopes(tenant_id, decision_id)
);

CREATE INDEX decision_evidence_ref_idx ON decision_evidence_links(tenant_id, evidence_kind, evidence_ref);

CREATE OR REPLACE FUNCTION swp_reject_audit_mutation() RETURNS trigger AS $$
BEGIN
  RAISE EXCEPTION 'assurance audit records are append-only';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER decision_envelopes_append_only
BEFORE UPDATE OR DELETE ON decision_envelopes
FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation();

CREATE TRIGGER decision_evidence_append_only
BEFORE UPDATE OR DELETE ON decision_evidence_links
FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation();
