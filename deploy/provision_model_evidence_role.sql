-- Provision a distinct, dedicated LOGIN role; run as schema owner.
\set ON_ERROR_STOP on
BEGIN;
SELECT 1 / CASE WHEN EXISTS (SELECT 1 FROM pg_roles r WHERE rolname=:'evidence_role'
 AND rolcanlogin AND NOT (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication)
 AND NOT EXISTS (SELECT 1 FROM pg_auth_members m WHERE m.member=r.oid)
 AND NOT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE c.relowner=r.oid AND n.nspname='public')
 AND NOT EXISTS (SELECT 1 FROM research_catalogue_access WHERE login_role=r.rolname)
) THEN 1 ELSE 0 END;
INSERT INTO model_evidence_access(login_role,tenant_id) VALUES(:'evidence_role',:'tenant');
GRANT USAGE ON SCHEMA public TO :"evidence_role";
GRANT EXECUTE ON FUNCTION swp_model_evidence_identity(text) TO :"evidence_role";
GRANT SELECT ON model_evidence_links TO :"evidence_role";
GRANT EXECUTE ON FUNCTION swp_link_model_evidence(text,uuid,uuid,timestamptz,timestamptz,text,text,text,text,bytea) TO :"evidence_role";
COMMIT;
