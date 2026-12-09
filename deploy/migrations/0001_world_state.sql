CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TABLE IF NOT EXISTS sources (
 tenant_id text NOT NULL,
 source_id text NOT NULL,
 name text NOT NULL,
 kind text NOT NULL,
 classification text NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY (tenant_id, source_id)
);

CREATE TABLE IF NOT EXISTS world_entity_revisions (
 revision_id uuid PRIMARY KEY,
 tenant_id text NOT NULL,
 entity_id uuid NOT NULL,
 entity_type text NOT NULL,
 geom geometry(Point,4326) NOT NULL,
 attributes jsonb NOT NULL,
 epistemic_status text NOT NULL CHECK (epistemic_status IN ('observed','estimated','predicted')),
 confidence real NOT NULL CHECK (confidence >= 0 AND confidence <= 1),
 source_id text NOT NULL,
 valid_from timestamptz NOT NULL,
 valid_to timestamptz,
 system_from timestamptz NOT NULL,
 system_to timestamptz,
 CHECK (valid_to IS NULL OR valid_from < valid_to),
 CHECK (system_to IS NULL OR system_from < system_to)
);
CREATE INDEX IF NOT EXISTS world_entity_tenant_time_idx ON world_entity_revisions(tenant_id, entity_id, valid_from, system_from);
CREATE INDEX IF NOT EXISTS world_entity_geom_idx ON world_entity_revisions USING gist(geom);

CREATE TABLE IF NOT EXISTS world_events (
 event_id uuid PRIMARY KEY, tenant_id text NOT NULL, event_type text NOT NULL, entity_id uuid,
 occurred_at timestamptz NOT NULL, observed_at timestamptz NOT NULL, source_id text NOT NULL, payload jsonb NOT NULL
);
CREATE TABLE IF NOT EXISTS world_relations (
 relation_id uuid PRIMARY KEY, tenant_id text NOT NULL, subject_id uuid NOT NULL, predicate text NOT NULL,
 object_id uuid NOT NULL, confidence real NOT NULL CHECK(confidence>=0 AND confidence<=1), source_id text NOT NULL,
 valid_from timestamptz NOT NULL, valid_to timestamptz, system_from timestamptz NOT NULL, system_to timestamptz
);
