#!/usr/bin/env bash
# All credentials and data in this test are disposable CI fixtures.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${DATABASE_URL:?disposable PostGIS database required}"
root=$(mktemp -d)
pid=''
restore_db=swp_catalogue_restore
cleanup(){
 if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
 rm -rf "$root"
}
trap cleanup EXIT
# Actual login roles, not SET ROLE: RLS is bound to the session identity.
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" <<'SQL'
CREATE ROLE swp_ci_cat_reader LOGIN PASSWORD 'fixture-only-reader' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE swp_ci_cat_admitter LOGIN PASSWORD 'fixture-only-admitter' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE swp_ci_cat_governor LOGIN PASSWORD 'fixture-only-governor' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE swp_ci_cat_other LOGIN PASSWORD 'fixture-only-other' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE swp_ci_cat_other_admit LOGIN PASSWORD 'fixture-only-other-admit' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE swp_ci_cat_other_govern LOGIN PASSWORD 'fixture-only-other-govern' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
SQL
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" -v tenant=public-demo -v reader=swp_ci_cat_reader -v admitter=swp_ci_cat_admitter -v governor=swp_ci_cat_governor -f deploy/provision_catalogue_roles.sql
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" -v tenant=other-cell -v reader=swp_ci_cat_other -v admitter=swp_ci_cat_other_admit -v governor=swp_ci_cat_other_govern -f deploy/provision_catalogue_roles.sql
url_for(){
 python3 - "$DATABASE_URL" "$1" "$2" "${3:-}" <<'PY'
import sys
from urllib.parse import urlsplit, urlunsplit, quote
u=urlsplit(sys.argv[1])
host=u.netloc.rsplit("@",1)[-1]
netloc=quote(sys.argv[2],safe="")+":"+quote(sys.argv[3],safe="")+"@"+host
print(urlunsplit((u.scheme,netloc,"/"+sys.argv[4] if sys.argv[4] else u.path,u.query,"")))
PY
}
export SWP_CATALOGUE_ADMIN_DATABASE_URL=$(url_for swp_ci_cat_admitter fixture-only-admitter)
export SWP_RESEARCH_CATALOG_DB_URL=$(url_for swp_ci_cat_reader fixture-only-reader)
governor_url=$(url_for swp_ci_cat_governor fixture-only-governor)
other_url=$(url_for swp_ci_cat_other fixture-only-other)
# Full inherited CAS, authentication and restart E2E now uses real restricted roles.
bash tests/e2e/run_catalogue_postgres.sh
fixture="$PWD/docs/releases/v0.9.0-dev.6/public-catalog/catalog2.json"
pin=$(sha256sum "$fixture" | cut -d' ' -f1)
policy=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["Reviews"][0]["PolicySHA"])' "$fixture")
reviewer=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["Reviews"][0]["Reviewer"])' "$fixture")
scalar(){ psql -XAt -v ON_ERROR_STOP=1 "$1" -c "$2"; }
reject_sql(){
 local diagnostic=$1 db=$2 query=$3
 if psql -X -v ON_ERROR_STOP=1 "$db" -c "$query" >"$root/sql.log" 2>&1; then echo 'unexpected SQL success' >&2; exit 1; fi
 grep -F "$diagnostic" "$root/sql.log"
}
[[ $(scalar "$SWP_RESEARCH_CATALOG_DB_URL" "SELECT count(*) FROM research_model_versions") == 1 ]]
[[ $(scalar "$SWP_RESEARCH_CATALOG_DB_URL" "SELECT count(*) FROM research_model_reviews") == 2 ]]
for table in research_catalogue_snapshots research_catalogue_heads research_model_versions research_model_reviews research_revocations; do
 [[ $(scalar "$other_url" "SELECT count(*) FROM $table") == 0 ]]
done
reject_sql 'permission denied' "$SWP_RESEARCH_CATALOG_DB_URL" "UPDATE research_catalogue_heads SET generation=1"
reject_sql 'permission denied' "$SWP_CATALOGUE_ADMIN_DATABASE_URL" "INSERT INTO research_revocations(tenant_id,kind,digest,reason) VALUES('public-demo','policy','$policy','forbidden')"
reject_sql 'permission denied' "$governor_url" "INSERT INTO research_catalogue_snapshots SELECT * FROM research_catalogue_snapshots"
reject_sql 'row-level security policy' "$governor_url" "INSERT INTO research_revocations(tenant_id,kind,digest,reason) VALUES('other-cell','policy','$policy','wrong tenant')"
reject_sql 'permission denied' "$SWP_CATALOGUE_ADMIN_DATABASE_URL" "DELETE FROM research_model_reviews"

export SWP_CELL_TENANT=public-demo SWP_STORAGE_BACKEND=postgres SWP_BIND=127.0.0.1:18084 SWP_MODELS_ENABLED=false
export SWP_READ_TOKEN=catalog-db-e2e-read-credential-000000000 SWP_INGEST_TOKEN=catalog-db-e2e-ingest-credential-0000000
export SWP_RESEARCH_CATALOG_DB_SHA256="$pin"
unset SWP_RESEARCH_CATALOG_PATH SWP_RESEARCH_CATALOG_SHA256
api="$PWD/target/debug/swp-api"
base=http://127.0.0.1:18084/api/v1/research
start(){ "$api" >"$root/api.log" 2>&1 & pid=$!; for i in $(seq 1 50); do if curl -fsS http://127.0.0.1:18084/healthz >/dev/null 2>&1; then return; fi; if ! kill -0 "$pid" 2>/dev/null; then cat "$root/api.log"; exit 1; fi; sleep .1; done; cat "$root/api.log"; return 1; }
stop(){ kill "$pid"; wait "$pid" || true; pid=''; }
status(){ local want=$1; shift; local got; got=$(curl -sS -o "$root/body" -w '%{http_code}' "$@"); [[ "$got" == "$want" ]] || { cat "$root/body"; echo "expected $want, got $got"; exit 1; }; }
read=(-H "Authorization: Bearer $SWP_READ_TOKEN")
assert_registry(){
 python3 - "$root/body" "$pin" "$1" <<'PY'
import json,sys
d=json.load(open(sys.argv[1]))
assert d["scope"]=="public-demo" and d["catalogue_sha256"]==sys.argv[2] and d["generation"]==2
assert d["production_activation_authorized"] is False
assert len(d["models"])==1 and len(d["reviews"])==2
assert d["models"][0]["state"]=="research_only"
assert all(r["authorization_revoked"] is (sys.argv[3]=="true") for r in d["reviews"])
assert all(r["grade_sha"] and r["ledger_head"] for r in d["reviews"])
PY
}
# Explicit reader credentials: owner, wrong role and missing URL all fail closed.
env -u SWP_RESEARCH_CATALOG_DB_URL python3 tests/e2e/expect_startup_rejection.py --log "$root/no-reader.log" --expected 'valid optional research catalogue configuration: "explicit catalogue reader URL required"' -- "$api"
SWP_RESEARCH_CATALOG_DB_URL="$DATABASE_URL" python3 tests/e2e/expect_startup_rejection.py --log "$root/owner-reader.log" --expected 'valid optional research catalogue configuration: "catalogue reader identity denied"' -- "$api"
SWP_RESEARCH_CATALOG_DB_URL="$SWP_CATALOGUE_ADMIN_DATABASE_URL" python3 tests/e2e/expect_startup_rejection.py --log "$root/wrong-reader.log" --expected 'valid optional research catalogue configuration: "catalogue reader identity denied"' -- "$api"
start
status 401 "$base/registry"
status 403 -H "Authorization: Bearer $SWP_INGEST_TOKEN" "$base/registry"
status 403 "${read[@]}" -H 'x-swp-tenant: other-cell' "$base/registry"
status 403 -X POST "${read[@]}" "$base/registry"
status 200 "${read[@]}" "$base/registry"
assert_registry false
# Governor revokes without changing sealed historical evidence or head pin.
psql -X -v ON_ERROR_STOP=1 "$governor_url" -c "INSERT INTO research_revocations(tenant_id,kind,digest,reason) VALUES('public-demo','reviewer','$reviewer','fixture compromised reviewer')"
status 200 "${read[@]}" "$base/registry"
assert_registry true
status 200 "${read[@]}" "$base/catalog"
cmp "$root/body" "$fixture"
curl -fsS -D "$root/headers" -o /dev/null "${read[@]}" "$base/catalog"
grep -qi '^x-swp-catalogue-purpose: historical-research-evidence' "$root/headers"
reject_sql 'permission denied' "$governor_url" "DELETE FROM research_revocations"
# Add a distinct synthetic review under the revoked key; storage must refuse it.
# This is an adversarial test only, never valid signed input.
python3 - "$fixture" "$root/third.json" "$pin" <<'PY'
import json,sys,copy
d=json.load(open(sys.argv[1]))
r=copy.deepcopy(d["Reviews"][-1])
r["Sequence"]+=1
r["RunID"]="synthetic-revoked"
d["Reviews"].append(r)
d["PreviousSHA"]=sys.argv[3]
json.dump(d,open(sys.argv[2],"w"))
PY
third_pin=$(sha256sum "$root/third.json" | cut -d' ' -f1)
if SWP_CATALOGUE_IMPORT_PATH="$root/third.json" SWP_CATALOGUE_IMPORT_SHA256="$third_pin" SWP_CATALOGUE_EXPECTED_HEAD="$pin" target/debug/swp-catalogue-admin >"$root/revoked.log" 2>&1; then echo 'revoked review admitted' >&2; exit 1; fi
grep -Fx 'Catalogue admission refused: catalogue review authorization revoked' "$root/revoked.log"
[[ $(scalar "$SWP_RESEARCH_CATALOG_DB_URL" "SELECT count(*) FROM research_catalogue_snapshots") == 2 ]]
[[ $(scalar "$SWP_RESEARCH_CATALOG_DB_URL" "SELECT count(*) FROM research_model_reviews") == 2 ]]
# Separate policy revocation persists and cannot be undone by the governor.
psql -X -v ON_ERROR_STOP=1 "$governor_url" -c "INSERT INTO research_revocations(tenant_id,kind,digest,reason) VALUES('public-demo','policy','$policy','fixture policy withdrawal')"
[[ $(scalar "$SWP_RESEARCH_CATALOG_DB_URL" "SELECT count(*) FROM research_revocations") == 2 ]]
stop

# Actual backup and restore, retaining permissions and external pin.
# Use client utilities from the same PostgreSQL major version as the server.
# On GitHub the service container contains the exact matching tools.
if [[ -n "${SWP_TEST_POSTGRES_CONTAINER:-}" ]]; then
 docker exec -i "$SWP_TEST_POSTGRES_CONTAINER" pg_dump --version
 docker exec -i "$SWP_TEST_POSTGRES_CONTAINER" pg_restore --version
 docker exec -i "$SWP_TEST_POSTGRES_CONTAINER" pg_dump --format=custom --no-owner "$DATABASE_URL" >"$root/swp.dump"
else
 server_major=$(scalar "$DATABASE_URL" "SELECT current_setting('server_version_num')::int / 10000")
 [[ $(pg_dump --version | grep -oE '[0-9]+\.[0-9]+' | head -1 | cut -d. -f1) == "$server_major" ]]
 [[ $(pg_restore --version | grep -oE '[0-9]+\.[0-9]+' | head -1 | cut -d. -f1) == "$server_major" ]]
 pg_dump --format=custom --no-owner --file="$root/swp.dump" "$DATABASE_URL"
fi
test -s "$root/swp.dump"
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" -c "CREATE DATABASE $restore_db"
restored=$(python3 - "$DATABASE_URL" "$restore_db" <<'PY'
import sys
from urllib.parse import urlsplit,urlunsplit
u=urlsplit(sys.argv[1])
print(urlunsplit((u.scheme,u.netloc,"/"+sys.argv[2],u.query,"")))
PY
)
if [[ -n "${SWP_TEST_POSTGRES_CONTAINER:-}" ]]; then
 docker exec -i "$SWP_TEST_POSTGRES_CONTAINER" pg_restore --exit-on-error --no-owner --dbname="$restored" <"$root/swp.dump"
else
 pg_restore --exit-on-error --no-owner --dbname="$restored" "$root/swp.dump"
fi
export DATABASE_URL="$restored"
export SWP_RESEARCH_CATALOG_DB_URL=$(url_for swp_ci_cat_reader fixture-only-reader)
[[ $(scalar "$SWP_RESEARCH_CATALOG_DB_URL" "SELECT count(*) FROM research_revocations") == 2 ]]
start
status 200 "${read[@]}" "$base/registry"
assert_registry true
status 200 "${read[@]}" "$base/catalog"
cmp "$root/body" "$fixture"
stop
echo 'Catalogue governance E2E PASS: restricted logins, RLS, registry, revocation, atomic refusal and backup/restore'
