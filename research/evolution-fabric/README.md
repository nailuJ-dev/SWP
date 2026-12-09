# Research worker
See `../../docs/architecture/EVOLUTION_FABRIC.md`. Use explicit local CSV paths for custom experiments with the same schema and native cadence. No arbitrary candidate code or remote data calls.

Optional isolated deployment configuration (not run in this environment): from repository root build the Dockerfile, then provision a private writable output directory owned by uid 65532 and mount the datasets read-only. Example, adjust absolute paths:

```sh
docker run --rm --network none --read-only --cap-drop ALL --security-opt no-new-privileges --memory 128m --memory-swap 128m --cpus 1 --pids-limit 32 \
  -v "$PWD/services/environment-models/testdata/mauna_loa_weekly.csv:/data/co2.csv:ro" \
  -v "$PWD/research/evolution-fabric/testdata/noaa_nino12_monthly.csv:/data/sst.csv:ro" \
  -v /absolute/private/research-output:/out:rw \
  swp-evolution:dev3 run -dev /data/co2.csv -independent /data/sst.csv -out /out/run-001
```
Use only a dedicated research volume and identity. No credentials or production mounts. Image tag is not pinned by digest and must be qualified; Docker unavailable in the current environment. This container does not provide isolation suitable for arbitrary untrusted code.

## dev.3 process protocol

From repository root, `bash tests/e2e/run_qualification.sh` reproduces the complete public protocol. Manual `prepare -dev <co2.csv> -out <public.json>`; `freeze -public <public.json> -out <frozen.json>`; then obtain SHA-256 of exact frozen file from custodian and run `grade -dev <co2.csv> -sst <sst.csv> -solar <solar.csv> -frozen <frozen.json> -expected-sha <sha256> -out <grade.json>`. `verify-grade` uses the same arguments and existing grade file. Each generated file must be new except verification. Do not supply full datasets to selection. `bash tests/e2e/run_qualification_docker.sh` isolates file mounts and network in separate containers. No production or confidential-grade claims.

Q3 uses `SWP-CATALOGUE-3`. The legacy `run` command is not the Q3 comparison. Run `go test -run '^$' -bench . -benchmem -count=3` and see the release profiling logs.

## dev.4 trusted protocol

Run `bash tests/e2e/run_trusted.sh` from repository root. See `docs/architecture/EVOLUTION_TRUST.md` for exact trust assumptions, CLI example, rotation and audit instructions. `trust-keygen`, `trust-policy`, `trust-authorize`, `trust-grade`, `trust-audit` are research-only. An external operator pins the policy and current ledger head. Never provide private keys to selector or commit them. Existing `grade` remains unsigned for public fixture compatibility.

## dev.5 review
New trust authorizations default to one hour, with explicit windows up to 24h. `review-create` and `review-verify` use an independent reviewer key and pinned ledger. See `../../docs/architecture/EVOLUTION_REVIEW.md` for commands and trust assumptions. No production promotion.

## dev.6 catalogue
Use `catalog-import` with independently pinned policy, ledger head, reviewer and exact frozen evidence, explicit tenant and new output. Use `catalog-verify -tenant CELL -catalog-pin PIN -out CATALOG`. See `../../docs/architecture/EVOLUTION_CATALOGUE.md`. Never provide production keys or network writes.
