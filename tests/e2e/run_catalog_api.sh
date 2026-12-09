#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
api=${SWP_API_BINARY:-$PWD/target/debug/swp-api}
[[ -x "$api" ]] || { echo 'Build swp-api first' >&2; exit 1; }
root=$(mktemp -d); pid=''; trap 'if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$root"' EXIT
export SWP_CELL_TENANT=public-demo SWP_STORAGE_BACKEND=memory SWP_BIND=127.0.0.1:18083 SWP_MODELS_ENABLED=false
export SWP_READ_TOKEN=catalog-e2e-read-credential-000000000000 SWP_INGEST_TOKEN=catalog-e2e-ingest-credential-000000000
cp docs/releases/v0.9.0-dev.6/public-catalog/catalog2.json "$root/catalog.json"
export SWP_RESEARCH_CATALOG_PATH="$root/catalog.json"
export SWP_RESEARCH_CATALOG_SHA256=$(cat docs/releases/v0.9.0-dev.6/public-catalog/catalog-pin.txt)
url=http://127.0.0.1:18083
start(){ "$api" > "$root/api.log" 2>&1 & pid=$!; for i in $(seq 1 50); do if curl -fsS "$url/healthz" >/dev/null 2>&1; then return; fi; if ! kill -0 "$pid" 2>/dev/null; then cat "$root/api.log"; exit 1; fi; sleep .1; done; cat "$root/api.log"; return 1; }
stop(){ kill "$pid"; wait "$pid" || true; pid=''; }
status(){ local want=$1; shift; local got; got=$(curl -sS -o "$root/body" -w '%{http_code}' "$@"); [[ "$got" == "$want" ]] || { echo "expected $want, got $got"; exit 1; }; }
read=(-H "Authorization: Bearer $SWP_READ_TOKEN")
start
status 401 "$url/api/v1/research/catalog"
status 403 -H "Authorization: Bearer $SWP_INGEST_TOKEN" "$url/api/v1/research/catalog"
status 403 "${read[@]}" -H 'x-swp-tenant: other-cell' "$url/api/v1/research/catalog"
status 403 -X POST "${read[@]}" "$url/api/v1/research/catalog"
status 200 "${read[@]}" "$url/api/v1/research/catalog"
cmp "$root/body" "$root/catalog.json"
curl -fsS -D "$root/headers" -o /dev/null "${read[@]}" "$url/api/v1/research/catalog"
grep -qi '^cache-control: no-store' "$root/headers"
stop
start
status 200 "${read[@]}" "$url/api/v1/research/catalog"; cmp "$root/body" "$root/catalog.json"
stop
SWP_RESEARCH_CATALOG_SHA256=$(printf '%064d' 0) python3 tests/e2e/expect_startup_rejection.py --log "$root/bad-pin.log" --expected 'valid optional research catalogue configuration: "catalogue size or digest mismatch"' -- "$api" || { cat "$root/bad-pin.log"; exit 1; }
SWP_CELL_TENANT=other-cell python3 tests/e2e/expect_startup_rejection.py --log "$root/bad-scope.log" --expected 'valid optional research catalogue configuration: "invalid research catalogue scope or state"' -- "$api" || { cat "$root/bad-scope.log"; exit 1; }
cat "$root/bad-pin.log" "$root/bad-scope.log"
unset SWP_RESEARCH_CATALOG_PATH SWP_RESEARCH_CATALOG_SHA256
start
status 404 "${read[@]}" "$url/api/v1/research/catalog"
stop
echo 'Rust catalogue API E2E PASS: authentication, tenant, exact bytes, no writes, restart, bad pin/scope, disabled default'
