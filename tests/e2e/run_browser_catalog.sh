#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(mktemp -d); api_pid=''; web_pid=''
cleanup(){ for pid in "$api_pid" "$web_pid"; do if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; done; rm -rf "$root"; }
trap cleanup EXIT
export SWP_CELL_TENANT=public-demo SWP_STORAGE_BACKEND=memory SWP_BIND=127.0.0.1:8080 SWP_MODELS_ENABLED=false
export SWP_READ_TOKEN=browser-fixture-read-credential-000000000 SWP_INGEST_TOKEN=browser-fixture-ingest-credential-0000000
export SWP_RESEARCH_CATALOG_PATH="$PWD/docs/releases/v0.9.0-dev.6/public-catalog/catalog2.json"
export SWP_RESEARCH_CATALOG_SHA256=$(cat docs/releases/v0.9.0-dev.6/public-catalog/catalog-pin.txt)
[[ -x target/debug/swp-api && -d web/dist ]] || { echo 'Build Rust API and web/dist first'; exit 1; }
target/debug/swp-api > "$root/api.log" 2>&1 & api_pid=$!
(cd web && exec node node_modules/vite/bin/vite.js preview --host 127.0.0.1 --port 4173 --strictPort) > "$root/web.log" 2>&1 & web_pid=$!
for url in http://127.0.0.1:8080/healthz http://127.0.0.1:4173/; do
  for _ in $(seq 1 100); do if curl -fsS "$url" >/dev/null 2>&1; then break; fi; sleep .2; done
  curl -fsS "$url" >/dev/null || { cat "$root/api.log" "$root/web.log"; exit 1; }
done
python3 tests/e2e/test_browser_catalog.py
