-- Run once per tenant with a migration-owner credential and a dedicated LOGIN.
\set ON_ERROR_STOP on
BEGIN;
SELECT 1 / CASE WHEN EXISTS (SELECT 1 FROM pg_roles r WHERE rolname=:'runtime_role'
 AND rolcanlogin AND NOT (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication)
 AND NOT EXISTS (SELECT 1 FROM pg_auth_members m WHERE m.member=r.oid)
 AND NOT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE c.relowner=r.oid AND n.nspname='public')
 AND NOT EXISTS (SELECT 1 FROM research_catalogue_access WHERE login_role=r.rolname)
 AND NOT EXISTS (SELECT 1 FROM model_evidence_access WHERE login_role=r.rolname)
) THEN 1 ELSE 0 END;
INSERT INTO world_runtime_access(login_role,tenant_id) VALUES(:'runtime_role',:'tenant');
GRANT USAGE ON SCHEMA public TO :"runtime_role";
GRANT EXECUTE ON FUNCTION swp_world_runtime_identity(text) TO :"runtime_role";
GRANT SELECT, INSERT ON sources,world_entity_revisions,world_events,world_relations,
 knowledge_documents,knowledge_chunks,knowledge_edges,evidence_links,decision_envelopes,
 decision_evidence_links,context_snapshots TO :"runtime_role";
GRANT UPDATE(system_to) ON world_entity_revisions TO :"runtime_role";
COMMIT;
