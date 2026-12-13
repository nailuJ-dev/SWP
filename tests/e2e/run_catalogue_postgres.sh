#!/usr/bin/env bash
# Disposable CI database only. Do not run against a customer's catalogue.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${DATABASE_URL:?disposable migrated PostGIS required}"
cargo build --locked -p swp-api
root=$(mktemp -d)
pid=''
cleanup(){ if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$root"; }
trap cleanup EXIT
api="$PWD/target/debug/swp-api"
admin="$PWD/target/debug/swp-catalogue-admin"
fixture="$PWD/docs/releases/v0.9.0-dev.6/public-catalog"
first="$fixture/catalog1.json"
second="$fixture/catalog2.json"
pin1=$(sha256sum "$first" | cut -d' ' -f1)
pin2=$(sha256sum "$second" | cut -d' ' -f1)
zero=$(printf '%064d' 0)
export SWP_CELL_TENANT=public-demo SWP_STORAGE_BACKEND=postgres SWP_BIND=127.0.0.1:18084 SWP_MODELS_ENABLED=false
export SWP_READ_TOKEN=catalog-db-e2e-read-credential-000000000 SWP_INGEST_TOKEN=catalog-db-e2e-ingest-credential-0000000
export SWP_CATALOGUE_ADMIN_DATABASE_URL="${SWP_CATALOGUE_ADMIN_DATABASE_URL:-$DATABASE_URL}"
unset SWP_RESEARCH_CATALOG_PATH SWP_RESEARCH_CATALOG_SHA256
url=http://127.0.0.1:18084
read=(-H "Authorization: Bearer $SWP_READ_TOKEN")
ingest=(-H "Authorization: Bearer $SWP_INGEST_TOKEN")
admit(){ SWP_CATALOGUE_IMPORT_PATH="$1" SWP_CATALOGUE_IMPORT_SHA256="$2" SWP_CATALOGUE_EXPECTED_HEAD="$3" "$admin"; }
reject(){ local diagnostic=$1; shift; if "$@" >"$root/rejected.log" 2>&1; then echo 'unexpected admission' >&2; exit 1; fi; grep -Fx "$diagnostic" "$root/rejected.log"; }
start(){ "$api" >"$root/api.log" 2>&1 & pid=$!; for i in $(seq 1 50); do if curl -fsS "$url/healthz" >/dev/null 2>&1; then return; fi; if ! kill -0 "$pid" 2>/dev/null; then cat "$root/api.log"; exit 1; fi; sleep .1; done; cat "$root/api.log"; return 1; }
stop(){ kill "$pid"; wait "$pid" || true; pid=''; }
status(){ local want=$1; shift; local got; got=$(curl -sS -o "$root/body" -w '%{http_code}' "$@"); [[ "$got" == "$want" ]] || { echo "expected $want, got $got"; exit 1; }; }

# Do not create a lineage without its predecessor or accept an altered pin.
reject 'Catalogue admission refused: catalogue head conflict' admit "$second" "$pin2" "$pin1"
reject 'Catalogue admission refused: catalogue size or digest mismatch' admit "$first" "$zero" "$zero"
admit "$first" "$pin1" "$zero" | grep -Fx "CATALOGUE Advanced $pin1"
admit "$first" "$pin1" "$zero" | grep -Fx "CATALOGUE AlreadyCurrent $pin1"
export SWP_RESEARCH_CATALOG_DB_SHA256="$pin1"
start
status 401 "$url/api/v1/research/catalog"
status 403 "${ingest[@]}" "$url/api/v1/research/catalog"
status 403 "${read[@]}" -H 'x-swp-tenant: other-cell' "$url/api/v1/research/catalog"
status 403 "${read[@]}" -X POST "$url/api/v1/research/catalog"
status 200 "${read[@]}" "$url/api/v1/research/catalog"
cmp "$root/body" "$first"

# Two clients racing the same reviewed snapshot: one advancement, one exact retry.
admit "$second" "$pin2" "$pin1" >"$root/a.log" & a=$!
admit "$second" "$pin2" "$pin1" >"$root/b.log" & b=$!
wait "$a"; wait "$b"
cat "$root/a.log" "$root/b.log" >"$root/race.log"
[[ $(grep -Fxc "CATALOGUE Advanced $pin2" "$root/race.log") == 1 ]]
[[ $(grep -Fxc "CATALOGUE AlreadyCurrent $pin2" "$root/race.log") == 1 ]]
status 503 "${read[@]}" "$url/api/v1/research/catalog"
reject 'Catalogue admission refused: catalogue head conflict' admit "$first" "$pin1" "$zero"
stop

# A different candidate with the same predecessor is a synthetic fork. The
# deliberately altered signature-bearing data is NOT cryptographically verified.
python3 - "$second" "$root/fork.json" <<'PY'
import json, sys
from pathlib import Path
doc = json.loads(Path(sys.argv[1]).read_bytes())
doc["Reviews"][1]["Reason"] = "synthetic storage fork, not a verified review"
Path(sys.argv[2]).write_text(json.dumps(doc))
PY
fork_pin=$(sha256sum "$root/fork.json" | cut -d' ' -f1)
reject 'Catalogue admission refused: catalogue head conflict' admit "$root/fork.json" "$fork_pin" "$pin1"

# Confirm exact SQL constraint errors, not an arbitrary command failure.
sql_reject(){ local diagnostic=$1; shift; if psql -X -v ON_ERROR_STOP=1 "$DATABASE_URL" -c "$1" >"$root/sql.log" 2>&1; then echo 'unexpected SQL mutation' >&2; exit 1; fi; grep -F "$diagnostic" "$root/sql.log"; }
sql_reject 'catalogue head must advance exactly one generation' "UPDATE research_catalogue_heads SET sha256='$pin1', generation=1 WHERE tenant_id='public-demo'"
sql_reject 'assurance audit records are append-only' "DELETE FROM research_catalogue_snapshots WHERE tenant_id='public-demo'"
sql_reject 'assurance audit records are append-only' "TRUNCATE research_catalogue_heads"
[[ $(psql -XAt -v ON_ERROR_STOP=1 "$DATABASE_URL" -c "SELECT count(*) FROM research_catalogue_snapshots WHERE tenant_id='public-demo'") == 2 ]]
[[ $(psql -XAt -v ON_ERROR_STOP=1 "$DATABASE_URL" -c "SELECT generation FROM research_catalogue_heads WHERE tenant_id='public-demo' AND sha256='$pin2'") == 2 ]]

# Old independent pin fails startup; new pin survives restart with exact bytes.
python3 tests/e2e/expect_startup_rejection.py --log "$root/stale.log" --expected 'valid optional research catalogue configuration: "catalogue head missing or stale"' -- "$api"
export SWP_RESEARCH_CATALOG_DB_SHA256="$pin2"
start
status 200 "${read[@]}" "$url/api/v1/research/catalog"
cmp "$root/body" "$second"
stop
start
status 200 "${read[@]}" "$url/api/v1/research/catalog"
cmp "$root/body" "$second"
curl -fsS -D "$root/headers" -o /dev/null "${read[@]}" "$url/api/v1/research/catalog"
grep -qi '^cache-control: no-store' "$root/headers"
stop
echo 'PostGIS catalogue E2E PASS: atomic admission, idempotency, concurrent retry, fork/rollback refusal, scope, stale pin and restart'
