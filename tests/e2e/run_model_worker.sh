#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(mktemp -d)
pid=''
cleanup(){ if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$root"; }
trap cleanup EXIT
export SWP_MODEL_ARCHIVE="$root/archive" SWP_CELL_TENANT=fixture-cell SWP_MODEL_TOKEN=fixture-only-model-token-000000000000000
export SWP_MODEL_E2E_URL=http://127.0.0.1:8091 SWP_MODEL_E2E_DIRECT=1 SWP_MODEL_E2E_RECEIPT="$root/receipt.json"
(cd services/environment-models && go build -o "$root/worker" .)
start(){ "$root/worker" >"$root/worker.log" 2>&1 & pid=$!; for i in $(seq 1 50);do if curl -fsS -H "Authorization: Bearer $SWP_MODEL_TOKEN" -H "X-SWP-Tenant: $SWP_CELL_TENANT" "$SWP_MODEL_E2E_URL/registry" >/dev/null 2>&1;then return 0;fi;sleep .1;done;cat "$root/worker.log";return 1; }
start
python3 tests/e2e/test_models.py Models.test_round_trip Models.test_access_and_bad_input Models.test_forecast_evaluation -v
kill "$pid";wait "$pid" || true;pid=''
start
SWP_MODEL_E2E_RESTART=1 python3 tests/e2e/test_models.py Models.test_restart_capture -v
