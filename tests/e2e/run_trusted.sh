#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
umask 077
mkdir "$root/ledger" "$root/empty" "$root/rotation"
(cd research/evolution-fabric && go build -trimpath -o "$root/worker" .)
w="$root/worker"
co2="$PWD/services/environment-models/testdata/mauna_loa_weekly.csv"
sst="$PWD/research/evolution-fabric/testdata/noaa_nino12_monthly.csv"
solar="$PWD/research/evolution-fabric/testdata/noaa_sunspots_annual.csv"
for role in custodian grader rotated; do "$w" trust-keygen -key "$root/$role.key" -pub "$root/$role.pub"; done
reject() { if "$@"; then echo "unexpected success: $1 $2" >&2; exit 1; fi; }
reject "$w" trust-policy -scope public-demo -epoch 1 -custodian-pub "$root/custodian.pub" -grader-pub "$root/custodian.pub" -out "$root/bad-policy.json"
pin=$("$w" trust-policy -scope public-demo -epoch 1 -custodian-pub "$root/custodian.pub" -grader-pub "$root/grader.pub" -out "$root/policy.json" | awk '{print $3}')
common=(-policy "$root/policy.json" -policy-pin "$pin")
zero=$(printf '%064d' 0)
"$w" prepare -dev "$co2" -out "$root/public.json"
"$w" freeze -public "$root/public.json" -out "$root/frozen.json"
data=(-dev "$co2" -sst "$sst" -solar "$solar" -frozen "$root/frozen.json")
"$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$zero"
reject "$w" trust-authorize "${common[@]}" "${data[@]}" -key "$root/grader.key" -head "$zero" -seq 1 -id trial1 -out "$root/bad.json"
"$w" trust-authorize "${common[@]}" "${data[@]}" -key "$root/custodian.key" -head "$zero" -seq 1 -id trial1 -out "$root/auth1.json"
args=("${common[@]}" "${data[@]}" -key "$root/grader.key" -ledger "$root/ledger" -head "$zero" -authorization "$root/auth1.json")
reject "$w" trust-grade "${args[@]}" -key "$root/custodian.key"
reject "$w" trust-grade "${args[@]}" -policy-pin "$zero"
# Exact datasets bound to signed authorization.
cp "$sst" "$root/changed.csv"; sed -i '2s/,[^,]*$/,0/' "$root/changed.csv"
reject "$w" trust-grade "${args[@]}" -sst "$root/changed.csv"
# Concurrent consumers: one successful receipt at most.
set +e
"$w" trust-grade "${args[@]}" > "$root/a.log" 2>&1 & a=$!
"$w" trust-grade "${args[@]}" > "$root/b.log" 2>&1 & b=$!
wait "$a"; aa=$?; wait "$b"; bb=$?
set -e
cat "$root/a.log" "$root/b.log"
[[ $((aa+bb)) == 1 ]]
head1=$(cat "$root/a.log" "$root/b.log" | awk '/^RECEIPT HEAD/{print $3}')
"$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$head1"
reject "$w" trust-grade "${args[@]}"
reject "$w" trust-audit "${common[@]}" -ledger "$root/empty" -head "$head1"
# Append a second signed event and detect rollback to first head.
"$w" trust-authorize "${common[@]}" "${data[@]}" -key "$root/custodian.key" -head "$head1" -seq 2 -id trial2 -out "$root/auth2.json"
head2=$("$w" trust-grade "${common[@]}" "${data[@]}" -key "$root/grader.key" -ledger "$root/ledger" -head "$head1" -authorization "$root/auth2.json" | awk '{print $3}')
"$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$head2"
reject "$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$head1"
# Policy rotation is a fresh epoch and separate ledger. Old signatures rejected under new pin.
pin2=$("$w" trust-policy -scope public-demo -epoch 2 -custodian-pub "$root/custodian.pub" -grader-pub "$root/rotated.pub" -out "$root/policy2.json" | awk '{print $3}')
reject "$w" trust-grade "${args[@]}" -policy "$root/policy2.json" -policy-pin "$pin2" -key "$root/rotated.key" -ledger "$root/rotation"
# Historic grade still replays under its original executable.
sha=$(sha256sum "$root/frozen.json" | cut -d' ' -f1)
"$w" verify-grade "${data[@]}" -expected-sha "$sha" -out "$root/ledger/000001/grade.json"
cmp "$root/ledger/000001/grade.json" "$root/ledger/000002/grade.json"
# Modification, deletion and incomplete entries fail closed.
cp "$root/ledger/000002/grade.json" "$root/grade-backup.json"
printf '{}' > "$root/ledger/000002/grade.json"
reject "$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$head2"
cp "$root/grade-backup.json" "$root/ledger/000002/grade.json"
mv "$root/ledger/000002" "$root/removed"
reject "$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$head2"
mv "$root/removed" "$root/ledger/000002"
mkdir "$root/ledger/000003"
reject "$w" trust-audit "${common[@]}" -ledger "$root/ledger" -head "$head2"
echo 'Trusted E2E PASS: role separation, dataset pin, concurrent one-shot, append, rollback, rotation, replay, tampering and incomplete slot'
