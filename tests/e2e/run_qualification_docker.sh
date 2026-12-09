#!/usr/bin/env bash
# Real mount/network/resource isolation gate; public fixtures only.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir "$root/public" "$root/frozen" "$root/grade" "$root/private"
cp services/environment-models/testdata/mauna_loa_weekly.csv "$root/private/co2.csv"
cp research/evolution-fabric/testdata/noaa_nino12_monthly.csv "$root/private/sst.csv"
cp research/evolution-fabric/testdata/noaa_sunspots_annual.csv "$root/private/solar.csv"
docker build -f research/evolution-fabric/Dockerfile -t swp-evolution:qualification .
run() { docker run --rm --network none --read-only --cap-drop ALL --security-opt no-new-privileges --memory 128m --memory-swap 128m --cpus 1 --pids-limit 64 --user "$(id -u):$(id -g)" "$@"; }
# Custodian preparation. Only the public prefix crosses the boundary.
run -v "$root/private:/private:ro" -v "$root/public:/out:rw" swp-evolution:qualification prepare -dev /private/co2.csv -out /out/public.json
# Selector receives no private mount, no production mount and no network.
run -v "$root/public:/public:ro" -v "$root/frozen:/out:rw" swp-evolution:qualification freeze -public /public/public.json -out /out/frozen.json
if run -v "$root/public:/public:ro" -v "$root/frozen:/out:rw" swp-evolution:qualification prepare -dev /private/co2.csv -out /out/leak.json; then echo 'unexpected access to private mount'; exit 1; fi
sha=$(sha256sum "$root/frozen/frozen.json" | cut -d' ' -f1)
for cmd in grade verify-grade; do
 run -v "$root/private:/private:ro" -v "$root/frozen:/frozen:ro" -v "$root/grade:/out:rw" swp-evolution:qualification "$cmd" -dev /private/co2.csv -sst /private/sst.csv -solar /private/solar.csv -frozen /frozen/frozen.json -expected-sha "$sha" -out /out/grade.json
done
# Isolation covers the fixture mount boundary, not a hostile-code security proof.
echo 'Containerized public qualification and replay PASS'
# Additional Trusted Evolution gate. Role keys are mounted in separate containers.
mkdir -m 700 "$root/custodian" "$root/grader" "$root/trust-public" "$root/ledger" "$root/auth"
for role in custodian grader; do
 run -v "$root/$role:/keys:rw" -v "$root/trust-public:/pub:rw" swp-evolution:qualification trust-keygen -key /keys/role.key -pub "/pub/$role.pub"
done
pin=$(run -v "$root/trust-public:/pub:rw" swp-evolution:qualification trust-policy -scope docker-public-demo -epoch 1 -custodian-pub /pub/custodian.pub -grader-pub /pub/grader.pub -out /pub/policy.json | awk '{print $3}')
zero=$(printf '%064d' 0)
# Selector gets neither keys nor private datasets. Forbidden invocation must fail.
if run -v "$root/public:/public:ro" -v "$root/frozen:/out:rw" swp-evolution:qualification trust-authorize -key /keys/role.key -policy /pub/policy.json -policy-pin "$pin" -head "$zero" -seq 1 -id forbidden -dev /private/co2.csv -sst /private/sst.csv -solar /private/solar.csv -frozen /out/frozen.json -out /out/forbidden.json; then echo 'unexpected access to role key'; exit 1; fi
run -v "$root/custodian:/keys:ro" -v "$root/private:/private:ro" -v "$root/frozen:/frozen:ro" -v "$root/trust-public:/pub:ro" -v "$root/auth:/auth:rw" swp-evolution:qualification trust-authorize -key /keys/role.key -policy /pub/policy.json -policy-pin "$pin" -head "$zero" -seq 1 -id docker-trial -dev /private/co2.csv -sst /private/sst.csv -solar /private/solar.csv -frozen /frozen/frozen.json -out /auth/signed.json
head=$(run -v "$root/grader:/keys:ro" -v "$root/private:/private:ro" -v "$root/frozen:/frozen:ro" -v "$root/trust-public:/pub:ro" -v "$root/auth:/auth:ro" -v "$root/ledger:/ledger:rw" swp-evolution:qualification trust-grade -key /keys/role.key -policy /pub/policy.json -policy-pin "$pin" -head "$zero" -dev /private/co2.csv -sst /private/sst.csv -solar /private/solar.csv -frozen /frozen/frozen.json -authorization /auth/signed.json -ledger /ledger | awk '{print $3}')
run -v "$root/trust-public:/pub:ro" -v "$root/ledger:/ledger:ro" swp-evolution:qualification trust-audit -policy /pub/policy.json -policy-pin "$pin" -head "$head" -ledger /ledger
cmp "$root/grade/grade.json" "$root/ledger/000001/grade.json"
echo 'Containerized role-key separation and signed public ledger PASS'
