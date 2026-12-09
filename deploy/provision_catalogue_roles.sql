-- Run as migration owner with explicitly provisioned, distinct LOGIN roles.
-- psql -v tenant=CELL -v reader=ROLE -v admitter=ROLE -v governor=ROLE -f ...
\set ON_ERROR_STOP on
BEGIN;
SELECT 1 / CASE WHEN (SELECT count(*) FROM pg_roles WHERE rolname IN (:'reader',:'admitter',:'governor')
    AND rolcanlogin AND NOT (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication)) = 3
    THEN 1 ELSE 0 END AS distinct_restricted_logins;
-- Do not allow direct membership in any other role (including schema owner).
SELECT 1 / CASE WHEN NOT EXISTS (SELECT 1 FROM pg_auth_members m JOIN pg_roles r ON r.oid=m.member
    WHERE r.rolname IN (:'reader',:'admitter',:'governor')) THEN 1 ELSE 0 END AS no_inherited_roles;
INSERT INTO research_catalogue_access(login_role,tenant_id,capability) VALUES
    (:'reader',:'tenant','reader'),(:'admitter',:'tenant','admitter'),(:'governor',:'tenant','governor');
GRANT USAGE ON SCHEMA public TO :"reader", :"admitter", :"governor";
GRANT EXECUTE ON FUNCTION swp_catalogue_allowed(text,text) TO :"reader", :"admitter", :"governor";
GRANT EXECUTE ON FUNCTION swp_catalogue_identity(text,text) TO :"reader", :"admitter", :"governor";
GRANT SELECT ON research_catalogue_snapshots,research_catalogue_heads,research_model_versions,research_model_reviews,research_revocations TO :"reader", :"admitter", :"governor";
GRANT INSERT ON research_catalogue_snapshots,research_catalogue_heads TO :"admitter";
GRANT UPDATE (sha256,generation) ON research_catalogue_heads TO :"admitter";
GRANT INSERT (tenant_id,kind,digest,reason) ON research_revocations TO :"governor";
COMMIT;
