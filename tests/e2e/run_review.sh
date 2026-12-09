#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(mktemp -d); trap 'rm -rf "$root"' EXIT
umask 077; mkdir "$root/ledger"
(cd research/evolution-fabric && go build -trimpath -o "$root/worker" .)
w="$root/worker"
co2="$PWD/services/environment-models/testdata/mauna_loa_weekly.csv"
sst="$PWD/research/evolution-fabric/testdata/noaa_nino12_monthly.csv"
solar="$PWD/research/evolution-fabric/testdata/noaa_sunspots_annual.csv"
for role in custodian grader reviewer wrong; do "$w" trust-keygen -key "$root/$role.key" -pub "$root/$role.pub"; done
reject(){ if "$@"; then echo "unexpected success: $1 $2" >&2; exit 1; fi; }
pin=$("$w" trust-policy -scope public-demo -epoch 1 -custodian-pub "$root/custodian.pub" -grader-pub "$root/grader.pub" -out "$root/policy.json" | awk '{print $3}')
common=(-policy "$root/policy.json" -policy-pin "$pin")
zero=$(printf '%064d' 0)
"$w" prepare -dev "$co2" -out "$root/public.json"
"$w" freeze -public "$root/public.json" -out "$root/frozen.json"
data=(-dev "$co2" -sst "$sst" -solar "$solar" -frozen "$root/frozen.json")
now=$(date +%s)
base=("${common[@]}" "${data[@]}" -key "$root/custodian.key" -head "$zero" -seq 1)
"$w" trust-authorize "${base[@]}" -id expired -not-before "$((now-100))" -expires-at "$((now-1))" -out "$root/expired.json"
"$w" trust-authorize "${base[@]}" -id future -not-before "$((now+600))" -expires-at "$((now+1200))" -out "$root/future.json"
reject "$w" trust-authorize "${base[@]}" -id partial -not-before "$now" -out "$root/partial.json"
reject "$w" trust-authorize "${base[@]}" -id unbounded -not-before 0 -expires-at 0 -out "$root/unbounded.json"
"$w" trust-authorize "${base[@]}" -id default -out "$root/default.json"
python3 - "$root/default.json" <<'PY2'
import json,sys
with open(sys.argv[1]) as f: a=json.load(f)
assert a['ExpiresAt']-a['NotBefore']==3600
PY2
grade=("${common[@]}" "${data[@]}" -key "$root/grader.key" -ledger "$root/ledger" -head "$zero")
reject "$w" trust-grade "${grade[@]}" -authorization "$root/expired.json"
reject "$w" trust-grade "${grade[@]}" -authorization "$root/future.json"
"$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$zero"
"$w" trust-authorize "${base[@]}" -id bounded -not-before "$now" -expires-at "$((now+600))" -out "$root/auth.json"
head=$("$w" trust-grade "${grade[@]}" -authorization "$root/auth.json" | awk '{print $3}')
review=("${common[@]}" -ledger "$root/ledger" -head "$head" -frozen "$root/frozen.json" -reviewer-pub "$root/reviewer.pub")
reject "$w" review-create "${review[@]}" -key "$root/reviewer.key" -decision promote -reason bad -review "$root/promote.json"
reject "$w" review-create "${review[@]}" -key "$root/custodian.key" -decision reject -reason bad -review "$root/role.json"
"$w" review-create "${review[@]}" -key "$root/reviewer.key" -decision request_research -reason 'Independent prospective validation required' -review "$root/review.json"
"$w" review-verify "${review[@]}" -review "$root/review.json"
reject "$w" review-create "${review[@]}" -key "$root/reviewer.key" -decision reject -reason overwrite -review "$root/review.json"
reject "$w" review-verify "${review[@]}" -reviewer-pub "$root/wrong.pub" -review "$root/review.json"
reject "$w" review-verify "${review[@]}" -head "$zero" -review "$root/review.json"
sed 's/Independent prospective validation required/Modified/' "$root/review.json" > "$root/tampered.json"
reject "$w" review-verify "${review[@]}" -review "$root/tampered.json"
# Optional public demo output, never keys. Caller must supply a new directory.
if [[ -n "${SWP_PUBLIC_REVIEW_DEMO:-}" ]]; then
 mkdir "$SWP_PUBLIC_REVIEW_DEMO"
 cp "$root/policy.json" "$root/reviewer.pub" "$root/frozen.json" "$root/review.json" "$SWP_PUBLIC_REVIEW_DEMO/"
 cp -r "$root/ledger" "$SWP_PUBLIC_REVIEW_DEMO/"
 printf '%s\n' "$pin" > "$SWP_PUBLIC_REVIEW_DEMO/policy-pin.txt"
 printf '%s\n' "$head" > "$SWP_PUBLIC_REVIEW_DEMO/head.txt"
fi
echo 'Review E2E PASS: validity window, no slot consumption on expired/future, independent reviewer, pinned projection, tampering, no promotion, no overwrite'

if [[ "${SWP_CATALOG_E2E:-}" == 1 ]]; then
 import=(catalog-import "${review[@]}" -tenant public-demo -review "$root/review.json")
 cpin=$("$w" "${import[@]}" -out "$root/catalog1.json" | awk '{print $2}')
 "$w" catalog-verify -tenant public-demo -catalog-pin "$cpin" -out "$root/catalog1.json"
 reject "$w" "${import[@]}" -tenant other-cell -out "$root/other.json"
 reject "$w" "${import[@]}" -review "$root/tampered.json" -out "$root/forged.json"
 reject "$w" "${import[@]}" -out "$root/catalog1.json"
 "$w" "${import[@]}" -previous "$root/catalog1.json" -previous-pin "$cpin" -out "$root/retry.json"
 cmp "$root/catalog1.json" "$root/retry.json"
 reject "$w" "${import[@]}" -previous "$root/catalog1.json" -previous-pin "$zero" -out "$root/badprior.json"
 "$w" review-create "${review[@]}" -key "$root/reviewer.key" -decision reject -reason 'Conflicting decision' -review "$root/conflict.json"
 reject "$w" "${import[@]}" -review "$root/conflict.json" -previous "$root/catalog1.json" -previous-pin "$cpin" -out "$root/conflict-catalog.json"
 # A second legitimate slot, using the same frozen selection and policy.
 "$w" trust-authorize "${base[@]}" -head "$head" -seq 2 -id next-run -out "$root/auth2.json"
 head2=$("$w" trust-grade "${grade[@]}" -head "$head" -authorization "$root/auth2.json" | awk '{print $3}')
 "$w" review-create "${review[@]}" -head "$head2" -key "$root/reviewer.key" -decision reject -reason 'Still research only' -review "$root/review2.json"
 cpin2=$("$w" "${import[@]}" -head "$head2" -review "$root/review2.json" -previous "$root/catalog1.json" -previous-pin "$cpin" -out "$root/catalog2.json" | awk '{print $2}')
 "$w" catalog-verify -tenant public-demo -catalog-pin "$cpin2" -out "$root/catalog2.json"
 reject "$w" catalog-verify -tenant other-cell -catalog-pin "$cpin2" -out "$root/catalog2.json"
 reject "$w" catalog-verify -tenant public-demo -catalog-pin "$cpin2" -out "$root/catalog1.json"
 python3 - "$root/catalog2.json" "$cpin" <<'PY3'
import json,sys
with open(sys.argv[1]) as f: c=json.load(f)
assert c['PreviousSHA']==sys.argv[2] and len(c['Reviews'])==2 and len(c['Models'])==1
assert len(c['Nodes'])==10 and len(c['Edges'])==12
assert all(m['State']=='research_only' for m in c['Models'])
assert {r['Decision'] for r in c['Reviews']}=={'request_research','reject'}
assert all(e['From'] in {n['ID'] for n in c['Nodes']} and e['To'] in {n['ID'] for n in c['Nodes']} for e in c['Edges'])
PY3
 # Tamper with the projection and rehash it; catalogue verifier reconstructs it.
 sed 's/research_only/active/' "$root/catalog2.json" > "$root/tampered-catalog.json"
 badpin=$(sha256sum "$root/tampered-catalog.json" | awk '{print $1}')
 reject "$w" catalog-verify -tenant public-demo -catalog-pin "$badpin" -out "$root/tampered-catalog.json"
 if [[ -n "${SWP_PUBLIC_CATALOG_DEMO:-}" ]]; then
  mkdir "$SWP_PUBLIC_CATALOG_DEMO"
  cp "$root/catalog1.json" "$root/catalog2.json" "$SWP_PUBLIC_CATALOG_DEMO/"
  printf '%s\n' "$cpin2" > "$SWP_PUBLIC_CATALOG_DEMO/catalog-pin.txt"
 fi
 echo 'Catalogue E2E PASS: anchored import, scope, idempotency, conflict, predecessor, projection and no activation'
fi
