-- RC2: one authoritative append-only research catalogue per tenant.
-- The operator admits independently verified and pinned snapshots; never a model activation.
CREATE TABLE research_catalogue_snapshots (
    tenant_id text NOT NULL CHECK (tenant_id ~ '^[A-Za-z0-9_.-]{1,100}$'),
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$' AND sha256 <> repeat('0',64)),
    previous_sha text,
    generation integer NOT NULL CHECK (generation BETWEEN 1 AND 64),
    sealed_bytes bytea NOT NULL CHECK (octet_length(sealed_bytes) BETWEEN 1 AND 2097152),
    admitted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id,sha256),
    UNIQUE (tenant_id,previous_sha),
    UNIQUE (tenant_id,generation),
    FOREIGN KEY (tenant_id,previous_sha) REFERENCES research_catalogue_snapshots(tenant_id,sha256),
    CHECK ((previous_sha IS NULL) = (generation = 1)),
    CHECK (encode(digest(sealed_bytes,'sha256'),'hex') = sha256),
    CHECK ((convert_from(sealed_bytes,'UTF8')::jsonb ->> 'Scope') IS NOT DISTINCT FROM tenant_id),
    CHECK ((convert_from(sealed_bytes,'UTF8')::jsonb ->> 'Schema') IS NOT DISTINCT FROM 'SWP-research-catalog-v1'),
    CHECK ((convert_from(sealed_bytes,'UTF8')::jsonb ->> 'PreviousSHA') IS NOT DISTINCT FROM coalesce(previous_sha,repeat('0',64))),
    CHECK (jsonb_array_length(convert_from(sealed_bytes,'UTF8')::jsonb -> 'Reviews') IS NOT DISTINCT FROM generation)
);
CREATE TABLE research_catalogue_heads (
    tenant_id text PRIMARY KEY,
    sha256 text NOT NULL,
    generation integer NOT NULL CHECK (generation BETWEEN 1 AND 64),
    FOREIGN KEY (tenant_id,sha256) REFERENCES research_catalogue_snapshots(tenant_id,sha256)
);

CREATE TRIGGER research_catalogue_snapshots_immutable BEFORE UPDATE OR DELETE ON research_catalogue_snapshots
    FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation();
CREATE TRIGGER research_catalogue_snapshots_no_truncate BEFORE TRUNCATE ON research_catalogue_snapshots
    FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation();

CREATE FUNCTION swp_catalogue_head_forward_only() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE predecessor text; next_generation integer;
BEGIN
    SELECT previous_sha, generation INTO STRICT predecessor, next_generation
      FROM research_catalogue_snapshots WHERE tenant_id=NEW.tenant_id AND sha256=NEW.sha256;
    IF NEW.generation <> next_generation THEN
        RAISE EXCEPTION 'catalogue generation mismatch';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF predecessor IS NOT NULL OR NEW.generation <> 1 THEN
            RAISE EXCEPTION 'catalogue head must begin at genesis';
        END IF;
    ELSIF NEW.tenant_id <> OLD.tenant_id OR predecessor IS DISTINCT FROM OLD.sha256
       OR NEW.generation <> OLD.generation + 1 THEN
        RAISE EXCEPTION 'catalogue head must advance exactly one generation';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER research_catalogue_heads_forward BEFORE INSERT OR UPDATE ON research_catalogue_heads
    FOR EACH ROW EXECUTE FUNCTION swp_catalogue_head_forward_only();
CREATE TRIGGER research_catalogue_heads_no_delete BEFORE DELETE ON research_catalogue_heads
    FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation();
CREATE TRIGGER research_catalogue_heads_no_truncate BEFORE TRUNCATE ON research_catalogue_heads
    FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation();
