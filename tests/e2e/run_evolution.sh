#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../research/evolution-fabric"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
go build -trimpath -o "$root/swp-evolution" .
"$root/swp-evolution" run -out "$root/evidence"
"$root/swp-evolution" verify -out "$root/evidence"
if "$root/swp-evolution" run -out "$root/evidence"; then echo 'overwrite accepted'; exit 1; fi
python3 - "$root/evidence/report.json" <<'PY'
import json,sys
p=sys.argv[1];r=json.load(open(p))['Report'];assert len(r['Trials'])==96;assert r['Status'] in ('rejected','challenger_review_only');assert len(r['Baseline'])==len(r['IndependentHoldout'])==3;assert r['Development']['SHA']!=r['Independent']['SHA'];assert r['Digest'];assert len(r['Archive'])>0
with open(p,'a') as f:f.write('\n')
PY
if "$root/swp-evolution" verify -out "$root/evidence"; then echo 'tampered report accepted'; exit 1; fi
echo 'Evolution process E2E: run, replay, overwrite rejection, tamper rejection PASS'
