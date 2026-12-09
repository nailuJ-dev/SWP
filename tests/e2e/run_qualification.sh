#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
co2="$PWD/services/environment-models/testdata/mauna_loa_weekly.csv"
sst="$PWD/research/evolution-fabric/testdata/noaa_nino12_monthly.csv"
solar="$PWD/research/evolution-fabric/testdata/noaa_sunspots_annual.csv"
(cd research/evolution-fabric && go build -trimpath -o "$root/worker" .)
w="$root/worker"
"$w" prepare -dev "$co2" -out "$root/public.json"
"$w" freeze -public "$root/public.json" -out "$root/frozen.json"
"$w" freeze -public "$root/public.json" -out "$root/frozen2.json"
cmp "$root/frozen.json" "$root/frozen2.json"
sha=$(sha256sum "$root/frozen.json" | cut -d' ' -f1)
args=(-dev "$co2" -sst "$sst" -solar "$solar" -frozen "$root/frozen.json" -expected-sha "$sha" -out "$root/grade.json")
"$w" grade "${args[@]}"
"$w" verify-grade "${args[@]}"
if "$w" grade "${args[@]}"; then echo 'overwrite accepted'; exit 1; fi
if "$w" freeze -public "$root/public.json" -dev "$co2" -out "$root/forbidden.json"; then echo 'private input accepted by selector'; exit 1; fi
if "$w" grade "${args[@]}" -expected-sha "$(printf '%064d' 0)" -out "$root/forbidden.json"; then echo 'wrong commitment accepted'; exit 1; fi
python3 - "$root" <<'PY'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]); f=json.loads((p/'frozen.json').read_text()); q=json.loads((p/'grade.json').read_text()); public=json.loads((p/'public.json').read_text())
assert len(public['Values'])==642 and public['Total']==856
assert len(f['Seeds'])==8 and sum(len(r['Trials']) for r in f['Searches'])==768
assert len(f['Exhaustive'])==77 and len(q['Datasets'])==3 and q['Status']=='public_research_only'
for r in f['Searches']:
 assert set(r['StrategyBest'])=={'grid','random','islands'}
 assert len(r['Migrations'])==12 and len(r['IslandArchive'])>0
 for strategy in r['StrategyBest']:
  trials=[t for t in r['Trials'] if t['Strategy']==strategy]
  assert len(trials)==32 and len({json.dumps(t['Genome'],sort_keys=True) for t in trials})==32
 assert {t['Island'] for t in r['Trials'] if t['Strategy']=='islands'}==set(range(4))
assert q['FrozenDigest']==f['Digest'] and all(len(d['Horizons'])==3 for d in q['Datasets'])
for d in q['Datasets']:
 for h in d['Horizons']:
  assert abs(h['MeanLossDelta']-(h['Candidate']['MAE']-h['Baseline']['MAE']))<1e-8
  assert h['Lower95']<=h['Upper95']
(p/'duplicate.json').write_text((p/'public.json').read_text().replace('"Total": 856','"Total": 856, "Total": 856'))
(p/'grade.json').write_text('{}')
PY
if "$w" freeze -public "$root/duplicate.json" -out "$root/forbidden.json"; then echo 'duplicate key accepted'; exit 1; fi
if "$w" verify-grade "${args[@]}"; then echo 'tampered evidence accepted'; exit 1; fi
echo 'Qualification process E2E PASS: freeze replay, grade replay, input isolation contract, commitment, duplicate key, overwrite and tamper rejection'
