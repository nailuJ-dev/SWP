#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build -f deploy/Dockerfile -t swp-api:qualification .
id=$(docker run -d --read-only --cap-drop ALL --security-opt no-new-privileges --memory 256m --pids-limit 128 -p 127.0.0.1::8080 -e SWP_BIND=0.0.0.0:8080 -e SWP_CELL_TENANT=image-fixture -e SWP_STORAGE_BACKEND=memory -e SWP_READ_TOKEN=image-fixture-read-credential-0000000000 -e SWP_INGEST_TOKEN=image-fixture-ingest-credential-00000000 swp-api:qualification)
trap 'docker logs "$id"; docker rm -f "$id" >/dev/null' EXIT
port=$(docker port "$id" 8080/tcp | cut -d: -f2)
url="http://127.0.0.1:$port"
for _ in $(seq 1 100); do if curl -fsS "$url/healthz" >/dev/null 2>&1; then break; fi; sleep .2; done
curl -fsS "$url/healthz" | python3 -c 'import json,sys; assert json.load(sys.stdin)["status"]=="ok"'
[[ $(curl -sS -o /dev/null -w '%{http_code}' "$url/api/v1/research/catalog") == 401 ]]
[[ $(curl -sS -o /dev/null -w '%{http_code}' -H 'Authorization: Bearer image-fixture-read-credential-0000000000' "$url/api/v1/research/catalog") == 404 ]]
[[ $(docker inspect --format '{{.Config.User}}' "$id") == 10001 ]]
echo 'API image E2E PASS: locked build, non-root, read-only, real health/auth and disabled catalogue'
