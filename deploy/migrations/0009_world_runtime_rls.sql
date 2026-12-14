-- Tenant-bound runtime roles for existing World, Knowledge and Assurance repositories.
-- A privileged schema owner remains a separate migration/backup trust boundary.
CREATE TABLE world_runtime_access (
 login_role name PRIMARY KEY,
 tenant_id text NOT NULL CHECK (tenant_id ~ '^[A-Za-z0-9][A-Za-z0-9_.-]{0,99}$')
);
REVOKE ALL ON world_runtime_access FROM PUBLIC;
CREATE FUNCTION swp_world_runtime_identity(cell text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
 SELECT EXISTS (
   SELECT 1 FROM public.world_runtime_access a JOIN pg_roles r ON r.rolname=a.login_role
   WHERE a.login_role=session_user AND a.tenant_id=cell AND r.rolcanlogin
     AND NOT (r.rolsuper OR r.rolbypassrls OR r.rolcreaterole OR r.rolcreatedb OR r.rolreplication)
     AND NOT EXISTS (SELECT 1 FROM pg_auth_members m WHERE m.member=r.oid)
     AND NOT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
                     WHERE c.relowner=r.oid AND n.nspname='public')
 )
$$;
REVOKE ALL ON FUNCTION swp_world_runtime_identity(text) FROM PUBLIC;
DO $$
DECLARE t text;
BEGIN
 FOREACH t IN ARRAY ARRAY['sources','world_entity_revisions','world_events','world_relations',
  'knowledge_documents','knowledge_chunks','knowledge_edges','evidence_links',
  'decision_envelopes','decision_evidence_links','context_snapshots'] LOOP
   EXECUTE format('REVOKE ALL ON public.%I FROM PUBLIC',t);
   EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY',t);
   EXECUTE format('CREATE POLICY world_runtime_read ON public.%I FOR SELECT USING (public.swp_world_runtime_identity(tenant_id))',t);
   EXECUTE format('CREATE POLICY world_runtime_insert ON public.%I FOR INSERT WITH CHECK (public.swp_world_runtime_identity(tenant_id))',t);
 END LOOP;
END $$;
CREATE POLICY world_runtime_close ON world_entity_revisions FOR UPDATE
 USING (public.swp_world_runtime_identity(tenant_id))
 WITH CHECK (public.swp_world_runtime_identity(tenant_id));
-- Prevent direct runtime rewrites of historical clocks. The repository closes an
-- open system interval once; data/valid-time changes are separate insertions.
CREATE FUNCTION swp_world_close_only() RETURNS trigger LANGUAGE plpgsql
SET search_path=pg_catalog,pg_temp AS $$
BEGIN
 IF OLD.system_to IS NOT NULL OR NEW.system_to IS NULL
    OR NEW.system_to<=OLD.system_from
    OR (to_jsonb(OLD)-'system_to') IS DISTINCT FROM (to_jsonb(NEW)-'system_to')
 THEN RAISE EXCEPTION 'world revision may only close an open system interval'; END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER world_revision_close_only BEFORE UPDATE ON world_entity_revisions
 FOR EACH ROW EXECUTE FUNCTION swp_world_close_only();
