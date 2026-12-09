-- v0.6: the Geo replay trace is in the existing immutable decision envelope.
-- Context snapshots are separately scoped and append-only. No rewrite of old audit rows.
-- Keep exact sealed bytes: JSONB may normalize key order and number representation.
ALTER TABLE decision_envelopes ADD COLUMN sealed_bytes bytea;
ALTER TABLE decision_envelopes ADD CONSTRAINT swp_decision_bytes_match CHECK (sealed_bytes IS NULL OR convert_from(sealed_bytes,'UTF8')::jsonb = envelope);
CREATE TABLE context_snapshots (
 tenant_id text NOT NULL,
 snapshot_id uuid NOT NULL,
 created_at timestamptz NOT NULL,
 digest text NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
 snapshot jsonb NOT NULL,
 sealed_bytes bytea NOT NULL,
 CHECK (convert_from(sealed_bytes,'UTF8')::jsonb = snapshot),
 PRIMARY KEY(tenant_id,snapshot_id),
 CHECK ((snapshot #>> '{capture,entity,tenant_id}') IS NOT DISTINCT FROM tenant_id),
 CHECK ((snapshot ->> 'snapshot_id') IS NOT DISTINCT FROM snapshot_id::text),
 CHECK ((snapshot ->> 'digest') IS NOT DISTINCT FROM digest)
);
CREATE INDEX context_snapshots_created_idx ON context_snapshots(tenant_id,created_at DESC);
CREATE TRIGGER context_snapshots_append_only BEFORE UPDATE OR DELETE ON context_snapshots FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation();
CREATE TRIGGER context_snapshots_no_truncate BEFORE TRUNCATE ON context_snapshots FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation();
