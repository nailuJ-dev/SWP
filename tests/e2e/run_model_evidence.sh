#!/usr/bin/env bash
# Disposable CI database only. Actual worker, API and separate evidence login.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${DATABASE_URL:?disposable migrated PostGIS required}"
root=$(mktemp -d)
api_pid=''; worker_pid=''
cleanup(){
 for pid in "$api_pid" "$worker_pid"; do if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; done
 rm -rf "$root"
}
trap cleanup EXIT
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" <<'SQL'
CREATE ROLE swp_ci_model_evidence LOGIN PASSWORD 'fixture-only-evidence' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE swp_ci_model_other LOGIN PASSWORD 'fixture-only-other-evidence' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
SQL
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" -v tenant=model-evidence-cell -v evidence_role=swp_ci_model_evidence -f deploy/provision_model_evidence_role.sql
psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" -v tenant=other-evidence-cell -v evidence_role=swp_ci_model_other -f deploy/provision_model_evidence_role.sql
url_for(){ python3 - "$DATABASE_URL" "$1" "$2" <<'PY'
import sys
from urllib.parse import urlsplit,urlunsplit,quote
u=urlsplit(sys.argv[1])
print(urlunsplit((u.scheme,quote(sys.argv[2],safe="")+":"+quote(sys.argv[3],safe="")+"@"+u.netloc.rsplit("@",1)[-1],u.path,u.query,"")))
PY
}
export SWP_MODEL_EVIDENCE_DB_URL=$(url_for swp_ci_model_evidence fixture-only-evidence)
other_url=$(url_for swp_ci_model_other fixture-only-other-evidence)
export SWP_CELL_TENANT=model-evidence-cell SWP_STORAGE_BACKEND=postgres SWP_MODELS_ENABLED=true SWP_BIND=127.0.0.1:18085
export SWP_READ_TOKEN=model-evidence-read-credential-000000000 SWP_INGEST_TOKEN=model-evidence-ingest-credential-0000000 SWP_MODEL_TOKEN=model-evidence-worker-credential-0000000
export SWP_MODEL_ARCHIVE="$root/archive"
export SWP_TEST_API=http://127.0.0.1:18085
export SWP_EVIDENCE_FIXTURE="$root/link.json"
(cd services/environment-models && go build -trimpath -o "$root/worker" .)
export SWP_MODEL_EVIDENCE_ENGINE_SHA256=$(sha256sum "$root/worker" | cut -d' ' -f1)
cargo build --locked -p swp-api
"$root/worker" >"$root/worker.log" 2>&1 & worker_pid=$!
start(){ target/debug/swp-api >"$root/api.log" 2>&1 & api_pid=$!; for i in $(seq 1 50); do if curl -fsS "$SWP_TEST_API/healthz" >/dev/null 2>&1; then return; fi; if ! kill -0 "$api_pid" 2>/dev/null; then cat "$root/api.log"; exit 1; fi; sleep .1; done; cat "$root/api.log"; return 1; }
stop(){ kill "$api_pid"; wait "$api_pid" || true; api_pid=''; }
SWP_MODEL_EVIDENCE_DB_URL="$DATABASE_URL" python3 tests/e2e/expect_startup_rejection.py --log "$root/owner.log" --expected 'valid optional model evidence configuration: "model evidence identity denied"' -- target/debug/swp-api
start
python3 tests/e2e/test_model_evidence.py
stop
start
SWP_EVIDENCE_RESTART=1 python3 tests/e2e/test_model_evidence.py
stop
[[ $(psql -XAt -v ON_ERROR_STOP=1 "$other_url" -c 'SELECT count(*) FROM model_evidence_links') == 0 ]]
[[ $(psql -XAt -v ON_ERROR_STOP=1 "$SWP_MODEL_EVIDENCE_DB_URL" -c 'SELECT count(*) FROM model_evidence_links') == 2 ]]
reject(){ local message=$1 db=$2 query=$3; if psql -X -v ON_ERROR_STOP=1 "$db" -c "$query" >"$root/sql.log" 2>&1; then echo 'unexpected SQL success' >&2; exit 1; fi; grep -F "$message" "$root/sql.log"; }
reject 'permission denied' "$SWP_MODEL_EVIDENCE_DB_URL" 'SELECT * FROM world_entity_revisions'
reject 'permission denied' "$SWP_MODEL_EVIDENCE_DB_URL" 'INSERT INTO model_evidence_links SELECT * FROM model_evidence_links'
reject 'assurance audit records are append-only' "$DATABASE_URL" 'UPDATE model_evidence_links SET capture_sha=capture_sha'
echo 'Model evidence E2E PASS: pinned replay, typed links, bitemporal cutoff, idempotency, scope, restricted role and restart'
