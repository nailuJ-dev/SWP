-- RC2: immutable model/provenance projection, prospective revocation and catalogue RLS.
-- The schema owner remains trusted; no operational model can be activated here.
CREATE TABLE research_model_versions (
    tenant_id text NOT NULL,
    frozen_sha text NOT NULL CHECK (frozen_sha ~ '^[0-9a-f]{64}$'),
    candidate jsonb NOT NULL CHECK (jsonb_typeof(candidate) = 'object'),
    first_catalogue_sha text NOT NULL,
    first_generation integer NOT NULL CHECK (first_generation BETWEEN 1 AND 64),
    state text NOT NULL DEFAULT 'research_only' CHECK (state = 'research_only'),
    PRIMARY KEY (tenant_id,frozen_sha),
    FOREIGN KEY (tenant_id,first_catalogue_sha) REFERENCES research_catalogue_snapshots(tenant_id,sha256)
);
CREATE TABLE research_model_reviews (
    tenant_id text NOT NULL,
    policy_sha text NOT NULL CHECK (policy_sha ~ '^[0-9a-f]{64}$'),
    sequence bigint NOT NULL CHECK (sequence > 0),
    run_id text NOT NULL CHECK (run_id ~ '^[A-Za-z0-9_.-]{1,100}$'),
    frozen_sha text NOT NULL,
    reviewer text NOT NULL CHECK (reviewer ~ '^[0-9a-f]{64}$'),
    grade_sha text NOT NULL CHECK (grade_sha ~ '^[0-9a-f]{64}$'),
    ledger_head text NOT NULL CHECK (ledger_head ~ '^[0-9a-f]{64}$'),
    decision text NOT NULL CHECK (decision IN ('reject','defer','request_research')),
    admitted_catalogue_sha text NOT NULL,
    admitted_generation integer NOT NULL CHECK (admitted_generation BETWEEN 1 AND 64),
    review jsonb NOT NULL,
    PRIMARY KEY (tenant_id,policy_sha,sequence),
    UNIQUE (tenant_id,policy_sha,run_id),
    FOREIGN KEY (tenant_id,frozen_sha) REFERENCES research_model_versions(tenant_id,frozen_sha),
    FOREIGN KEY (tenant_id,admitted_catalogue_sha) REFERENCES research_catalogue_snapshots(tenant_id,sha256)
);
CREATE INDEX research_model_reviews_frozen_idx ON research_model_reviews(tenant_id,frozen_sha);
CREATE TABLE research_revocations (
    tenant_id text NOT NULL CHECK (tenant_id ~ '^[A-Za-z0-9_.-]{1,100}$'),
    kind text NOT NULL CHECK (kind IN ('reviewer','policy')),
    digest text NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 512 AND octet_length(reason) <= 2048),
    recorded_by name NOT NULL DEFAULT session_user,
    revoked_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id,kind,digest)
);

-- Serialize revocation with the same per-cell transaction lock as admission.
CREATE FUNCTION swp_catalogue_revocation_lock() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended('swp-catalogue:' || NEW.tenant_id,0));
    NEW.recorded_by := session_user;
    NEW.revoked_at := clock_timestamp();
    RETURN NEW;
END $$;
CREATE TRIGGER research_revocations_lock BEFORE INSERT ON research_revocations
    FOR EACH ROW EXECUTE FUNCTION swp_catalogue_revocation_lock();

-- Only the migration owner and the owner-controlled trigger may write projections.
-- Verify historical rows and the exact candidate-to-review mapping, not signatures.
CREATE FUNCTION swp_catalogue_project_snapshot(cell text, pin text, gen integer, raw bytea)
RETURNS void LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp AS $$
DECLARE doc jsonb := convert_from(raw,'UTF8')::jsonb;
        m jsonb; r jsonb; old_review jsonb; old_candidate jsonb; added integer := 0;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended('swp-catalogue:' || cell,0));
    IF (SELECT count(*) FROM public.research_model_reviews WHERE tenant_id=cell) <> gen-1
       OR jsonb_array_length(doc->'Reviews') IS DISTINCT FROM gen
       OR jsonb_typeof(doc->'Models') IS DISTINCT FROM 'array'
       OR jsonb_array_length(doc->'Models') NOT BETWEEN 1 AND 64
       OR (SELECT count(DISTINCT value->>'FrozenSHA') FROM jsonb_array_elements(doc->'Models')) <> jsonb_array_length(doc->'Models')
    THEN RAISE EXCEPTION 'catalogue registry lineage mismatch'; END IF;
    IF EXISTS (
        SELECT 1 FROM public.research_model_reviews prior WHERE prior.tenant_id=cell
        AND NOT EXISTS (SELECT 1 FROM jsonb_array_elements(doc->'Reviews') v WHERE v=prior.review)
    ) THEN RAISE EXCEPTION 'catalogue historical review missing or rewritten'; END IF;
    FOR m IN SELECT value FROM jsonb_array_elements(doc->'Models') LOOP
        IF m->>'State' IS DISTINCT FROM 'research_only'
           OR NOT EXISTS (SELECT 1 FROM jsonb_array_elements(doc->'Reviews') v WHERE v->>'FrozenSHA'=m->>'FrozenSHA' AND v->'Candidate'=m->'Candidate')
        THEN RAISE EXCEPTION 'catalogue model evidence mismatch'; END IF;
        INSERT INTO public.research_model_versions(tenant_id,frozen_sha,candidate,first_catalogue_sha,first_generation)
        VALUES(cell,m->>'FrozenSHA',m->'Candidate',pin,gen) ON CONFLICT (tenant_id,frozen_sha) DO NOTHING;
        SELECT candidate INTO STRICT old_candidate FROM public.research_model_versions
          WHERE tenant_id=cell AND frozen_sha=m->>'FrozenSHA';
        IF old_candidate IS DISTINCT FROM m->'Candidate' THEN RAISE EXCEPTION 'catalogue model rewrite'; END IF;
    END LOOP;
    FOR r IN SELECT value FROM jsonb_array_elements(doc->'Reviews') LOOP
        IF r->>'Schema' IS DISTINCT FROM 'SWP-research-review-v1'
           OR r->>'Scope' IS DISTINCT FROM cell OR r->>'State' IS DISTINCT FROM 'champion_retained'
           OR NOT EXISTS (SELECT 1 FROM jsonb_array_elements(doc->'Models') v WHERE v->>'FrozenSHA'=r->>'FrozenSHA' AND v->'Candidate'=r->'Candidate')
        THEN RAISE EXCEPTION 'catalogue review evidence mismatch'; END IF;
        SELECT review INTO old_review FROM public.research_model_reviews
          WHERE tenant_id=cell AND policy_sha=r->>'PolicySHA' AND sequence=(r->>'Sequence')::bigint;
        IF FOUND THEN
            IF old_review IS DISTINCT FROM r THEN RAISE EXCEPTION 'catalogue historical review rewrite'; END IF;
        ELSE
            IF EXISTS (SELECT 1 FROM public.research_revocations WHERE tenant_id=cell
                AND ((kind='reviewer' AND digest=r->>'Reviewer') OR (kind='policy' AND digest=r->>'PolicySHA')))
            THEN RAISE EXCEPTION 'catalogue review authorization revoked'; END IF;
            INSERT INTO public.research_model_reviews(tenant_id,policy_sha,sequence,run_id,frozen_sha,reviewer,grade_sha,ledger_head,decision,admitted_catalogue_sha,admitted_generation,review)
            VALUES(cell,r->>'PolicySHA',(r->>'Sequence')::bigint,r->>'RunID',r->>'FrozenSHA',r->>'Reviewer',r->>'GradeSHA',r->>'Head',r->>'Decision',pin,gen,r);
            added := added+1;
        END IF;
    END LOOP;
    IF added <> 1 THEN RAISE EXCEPTION 'catalogue must add exactly one registry review'; END IF;
END $$;
REVOKE ALL ON FUNCTION swp_catalogue_project_snapshot(text,text,integer,bytea) FROM PUBLIC;

-- Upgrade existing 0006 lineages without rewriting sealed snapshots.
DO $$
DECLARE s record;
BEGIN
    FOR s IN SELECT tenant_id,sha256,generation,sealed_bytes FROM research_catalogue_snapshots ORDER BY tenant_id,generation LOOP
        PERFORM swp_catalogue_project_snapshot(s.tenant_id,s.sha256,s.generation,s.sealed_bytes);
    END LOOP;
    IF EXISTS (SELECT 1 FROM research_catalogue_snapshots snapshot
        LEFT JOIN research_catalogue_heads h USING (tenant_id) WHERE h.generation IS NULL OR h.generation < snapshot.generation)
    THEN RAISE EXCEPTION 'orphan catalogue snapshots must be repaired before upgrade'; END IF;
END $$;
CREATE FUNCTION swp_catalogue_project_insert() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    PERFORM public.swp_catalogue_project_snapshot(NEW.tenant_id,NEW.sha256,NEW.generation,NEW.sealed_bytes);
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION swp_catalogue_project_insert() FROM PUBLIC;
CREATE TRIGGER research_catalogue_project AFTER INSERT ON research_catalogue_snapshots
    FOR EACH ROW EXECUTE FUNCTION swp_catalogue_project_insert();

-- A committed snapshot must belong to the authoritative chain; no orphan writes.
CREATE FUNCTION swp_catalogue_require_head() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM public.research_catalogue_heads WHERE tenant_id=NEW.tenant_id AND generation>=NEW.generation)
    THEN RAISE EXCEPTION 'catalogue snapshot must advance head atomically'; END IF;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION swp_catalogue_require_head() FROM PUBLIC;
CREATE CONSTRAINT TRIGGER research_catalogue_atomic_head AFTER INSERT ON research_catalogue_snapshots
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION swp_catalogue_require_head();

DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['research_model_versions','research_model_reviews','research_revocations'] LOOP
        EXECUTE format('CREATE TRIGGER immutable_rows BEFORE UPDATE OR DELETE ON %I FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation()',t);
        EXECUTE format('CREATE TRIGGER immutable_truncate BEFORE TRUNCATE ON %I FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation()',t);
    END LOOP;
END $$;

-- Dedicated login identity, not a caller-controlled tenant GUC.
CREATE TABLE research_catalogue_access (
    login_role name PRIMARY KEY,
    tenant_id text NOT NULL CHECK (tenant_id ~ '^[A-Za-z0-9_.-]{1,100}$'),
    capability text NOT NULL CHECK (capability IN ('reader','admitter','governor'))
);
REVOKE ALL ON research_catalogue_access FROM PUBLIC;
CREATE FUNCTION swp_catalogue_allowed(cell text, requested text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
    SELECT EXISTS (SELECT 1 FROM public.research_catalogue_access
        WHERE login_role=session_user AND tenant_id=cell AND (requested='read' OR capability=requested))
$$;
REVOKE ALL ON FUNCTION swp_catalogue_allowed(text,text) FROM PUBLIC;

DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['research_catalogue_snapshots','research_catalogue_heads','research_model_versions','research_model_reviews','research_revocations'] LOOP
        EXECUTE format('REVOKE ALL ON %I FROM PUBLIC',t);
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',t);
        EXECUTE format('CREATE POLICY catalogue_read ON %I FOR SELECT USING (public.swp_catalogue_allowed(tenant_id,''read''))',t);
    END LOOP;
END $$;
CREATE POLICY catalogue_admit_snapshot ON research_catalogue_snapshots FOR INSERT
    WITH CHECK (public.swp_catalogue_allowed(tenant_id,'admitter'));
CREATE POLICY catalogue_admit_head ON research_catalogue_heads FOR INSERT
    WITH CHECK (public.swp_catalogue_allowed(tenant_id,'admitter'));
CREATE POLICY catalogue_advance_head ON research_catalogue_heads FOR UPDATE
    USING (public.swp_catalogue_allowed(tenant_id,'admitter'))
    WITH CHECK (public.swp_catalogue_allowed(tenant_id,'admitter'));
CREATE POLICY catalogue_revoke ON research_revocations FOR INSERT
    WITH CHECK (public.swp_catalogue_allowed(tenant_id,'governor'));
