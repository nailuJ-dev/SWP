-- RC2: explicit database identity and immutable model evidence links.
-- Keep physical state untouched. Link a replayed receipt to a historical revision.
CREATE FUNCTION swp_catalogue_identity(cell text, requested text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
 SELECT EXISTS (
   SELECT 1 FROM public.research_catalogue_access a JOIN pg_roles r ON r.rolname=a.login_role
   WHERE a.login_role=session_user AND a.tenant_id=cell AND a.capability=requested
     AND r.rolcanlogin AND NOT (r.rolsuper OR r.rolbypassrls OR r.rolcreaterole OR r.rolcreatedb OR r.rolreplication)
     AND NOT EXISTS (SELECT 1 FROM pg_auth_members m WHERE m.member=r.oid)
     AND NOT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
                     WHERE c.relowner=r.oid AND n.nspname='public')
 )
$$;
REVOKE ALL ON FUNCTION swp_catalogue_identity(text,text) FROM PUBLIC;
DO $$
DECLARE a record;
BEGIN
 FOR a IN SELECT login_role FROM research_catalogue_access LOOP
   EXECUTE format('GRANT EXECUTE ON FUNCTION swp_catalogue_identity(text,text) TO %I',a.login_role);
 END LOOP;
END $$;

CREATE TABLE model_evidence_access (
 login_role name PRIMARY KEY,
 tenant_id text NOT NULL CHECK (tenant_id ~ '^[A-Za-z0-9][A-Za-z0-9_.-]{0,99}$')
);
REVOKE ALL ON model_evidence_access FROM PUBLIC;
CREATE FUNCTION swp_model_evidence_identity(cell text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
 SELECT EXISTS (
   SELECT 1 FROM public.model_evidence_access a JOIN pg_roles r ON r.rolname=a.login_role
   WHERE a.login_role=session_user AND a.tenant_id=cell AND r.rolcanlogin
     AND NOT (r.rolsuper OR r.rolbypassrls OR r.rolcreaterole OR r.rolcreatedb OR r.rolreplication)
     AND NOT EXISTS (SELECT 1 FROM pg_auth_members m WHERE m.member=r.oid)
     AND NOT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
                     WHERE c.relowner=r.oid AND n.nspname='public')
 )
$$;
REVOKE ALL ON FUNCTION swp_model_evidence_identity(text) FROM PUBLIC;

ALTER TABLE world_entity_revisions ADD CONSTRAINT swp_revision_tenant_entity_unique UNIQUE(tenant_id,entity_id,revision_id);
CREATE TABLE model_evidence_links (
 tenant_id text NOT NULL,
 entity_id uuid NOT NULL,
 revision_id uuid NOT NULL,
 capture_id text NOT NULL CHECK (capture_id ~ '^[0-9a-f]{32}$'),
 capture_sha text NOT NULL CHECK (capture_sha ~ '^[0-9a-f]{64}$'),
 engine_sha text NOT NULL CHECK (engine_sha ~ '^[0-9a-f]{64}$'),
 epistemic_status text NOT NULL CHECK (epistemic_status IN ('estimated','predicted','evaluation')),
 valid_at timestamptz NOT NULL,
 known_at timestamptz NOT NULL,
 linked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 sealed_receipt bytea NOT NULL CHECK (octet_length(sealed_receipt) BETWEEN 1 AND 131072),
 receipt_sha text NOT NULL CHECK (receipt_sha ~ '^[0-9a-f]{64}$'),
 PRIMARY KEY(tenant_id,entity_id,capture_id),
 FOREIGN KEY(tenant_id,entity_id,revision_id) REFERENCES world_entity_revisions(tenant_id,entity_id,revision_id),
 CHECK (known_at <= linked_at),
 CHECK (encode(digest(sealed_receipt,'sha256'),'hex')=receipt_sha),
 CHECK ((convert_from(sealed_receipt,'UTF8')::jsonb->>'id') IS NOT DISTINCT FROM capture_id),
 CHECK ((convert_from(sealed_receipt,'UTF8')::jsonb->>'sha256') IS NOT DISTINCT FROM capture_sha),
 CHECK ((convert_from(sealed_receipt,'UTF8')::jsonb->>'engine_sha256') IS NOT DISTINCT FROM engine_sha),
 CHECK ((convert_from(sealed_receipt,'UTF8')::jsonb->>'reproducibility') IS NOT DISTINCT FROM 'same_binary_offline_reexecution')
);
CREATE INDEX model_evidence_time_idx ON model_evidence_links(tenant_id,entity_id,linked_at,capture_id);
CREATE TRIGGER model_evidence_immutable BEFORE UPDATE OR DELETE ON model_evidence_links
 FOR EACH ROW EXECUTE FUNCTION swp_reject_audit_mutation();
CREATE TRIGGER model_evidence_no_truncate BEFORE TRUNCATE ON model_evidence_links
 FOR EACH STATEMENT EXECUTE FUNCTION swp_reject_audit_mutation();
REVOKE ALL ON model_evidence_links FROM PUBLIC;
ALTER TABLE model_evidence_links ENABLE ROW LEVEL SECURITY;
CREATE POLICY model_evidence_read ON model_evidence_links FOR SELECT USING (public.swp_model_evidence_identity(tenant_id));

-- No direct INSERT grant. The restricted API identity invokes this function,
-- which resolves the exact historical revision in the same transaction.
CREATE FUNCTION swp_link_model_evidence(cell text, entity uuid, revision uuid, v_at timestamptz,
 k_at timestamptz, capture text, cap_sha text, eng_sha text, epistemic text, raw bytea)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE old public.model_evidence_links%ROWTYPE; receipt jsonb; model text; expected text;
BEGIN
 IF NOT public.swp_model_evidence_identity(cell) THEN RAISE EXCEPTION 'model evidence identity denied'; END IF;
 IF k_at > clock_timestamp() OR v_at > clock_timestamp() THEN RAISE EXCEPTION 'model evidence future context'; END IF;
 IF octet_length(raw) NOT BETWEEN 1 AND 131072 THEN RAISE EXCEPTION 'invalid model receipt'; END IF;
 receipt := convert_from(raw,'UTF8')::jsonb;
 model := receipt #>> '{output,model}';
 expected := CASE model
   WHEN 'environment.scalar-forecast.v1' THEN 'predicted'
   WHEN 'environment.forecast-evaluation.v1' THEN 'evaluation'
   WHEN 'environment.series-mad.v1' THEN 'estimated'
   WHEN 'environment.ndvi-summary.v1' THEN 'estimated'
   WHEN 'environment.sar-power-summary.v1' THEN 'estimated'
   WHEN 'environment.scalar-fusion.v1' THEN 'estimated'
   ELSE NULL END;
 IF expected IS NULL OR epistemic IS DISTINCT FROM expected THEN RAISE EXCEPTION 'invalid model evidence type'; END IF;
 PERFORM pg_advisory_xact_lock(hashtextextended('swp-model-evidence:'||cell,0));
 SELECT * INTO old FROM public.model_evidence_links WHERE tenant_id=cell AND entity_id=entity AND capture_id=capture;
 IF FOUND THEN
   IF old.revision_id=revision AND old.valid_at=v_at AND old.known_at=k_at
      AND old.capture_sha=cap_sha AND old.engine_sha=eng_sha AND old.sealed_receipt=raw
   THEN RETURN false; END IF;
   RAISE EXCEPTION 'model evidence conflict';
 END IF;
 IF NOT EXISTS (SELECT 1 FROM public.world_entity_revisions w
  WHERE w.tenant_id=cell AND w.entity_id=entity AND w.revision_id=revision
    AND w.valid_from<=v_at AND (w.valid_to IS NULL OR v_at<w.valid_to)
    AND w.system_from<=k_at AND (w.system_to IS NULL OR k_at<w.system_to))
 THEN RAISE EXCEPTION 'model evidence revision unavailable'; END IF;
 IF (SELECT count(*) FROM public.model_evidence_links WHERE tenant_id=cell) >= 1024
 THEN RAISE EXCEPTION 'model evidence quota exhausted'; END IF;
 INSERT INTO public.model_evidence_links(tenant_id,entity_id,revision_id,capture_id,capture_sha,engine_sha,epistemic_status,valid_at,known_at,sealed_receipt,receipt_sha)
 VALUES(cell,entity,revision,capture,cap_sha,eng_sha,epistemic,v_at,k_at,raw,encode(public.digest(raw,'sha256'),'hex'));
 RETURN true;
END $$;
REVOKE ALL ON FUNCTION swp_link_model_evidence(text,uuid,uuid,timestamptz,timestamptz,text,text,text,text,bytea) FROM PUBLIC;
