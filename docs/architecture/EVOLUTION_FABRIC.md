# Evolution Fabric — v0.9.0-dev.1

Research Lane only, no production route. The Go standard-library worker is an independent executable (ADR 0008). Rust remains the production gateway. This is bounded algorithm/configuration search, not an LLM coding agent or autonomous deployment system.

## Experiment protocol
- Fixed objective: mean validation MASE over native horizons 1, 4, 12. Baseline persistence. Default seed 42, 32 trials per strategy, 96 total. Allowed candidates: persistence, seasonal naïve, moving average, simple exponential smoothing, Holt, drift, AR(1), weighted seasonal/persistence ensemble, seasonal drift. Only enumerated typed parameters can vary; no code, URLs, scripts, plugins or evaluator edits.
- Dataset validation: CSV schema, strict chronology, bounded file and sample count, finite physical measurements. Weekly CO2, monthly SST with 52/12 sample seasonal period; 52 weeks is an approximation to the annual cycle. A fixed rolling history of up to 156 samples, never beyond the forecast origin. Forecasts are retrospective and prior observed target values can become history for later origins, as in sequential forecasting.
- First 40% provides scaling and initial history, 40–55% residual calibration, 55–75% development selection, last 25% holdout. Horizon-specific start excludes targets whose origins precede their block. Independent SST is never used for search. Its early blocks provide history, MASE scaling, and empirical interval radius. It is not a secret dataset; protection is logical separation, not OS-enforced private grading. No test-set tuning performed after first result.
- Grid (evenly spaced indices in finite catalogue), random (without replacement), and evolutionary search (archive-directed mutation; same-kind window crossover). Equal trial budgets, not equal unique genomes or wall-clock compute. Coarse MAP-Elites-inspired categorical cells are algorithm family and complexity tier (correlated, not a fully independent 2D descriptor). Pareto set minimizes validation MASE and a heuristic complexity tier, not measured latency. Deterministic sorted archive sampling; ledger includes parent/other parent, genome, metrics and disposition. Rejected trial reasons are recorded, not automatically converted to new tests.
- The evaluator accepts only typed genomes and passes only metrics to the selection loop; evaluator and generator run in one trusted process. Frozen winner only evaluated against persistence on two holdouts. Gate: average relative MAE reduction >=2% on each dataset AND every horizon <=5% regression. A passing candidate may be marked `challenger_review_only`; failing candidate is `rejected`. No promotion, shadow/canary or model update exists. Coverage, interval width, bias, RMSE, pinball, MASE and MAE recorded; interval metrics are diagnostic rather than gate criteria. Residual interval is empirical and not a guarantee of calibration. No CRPS claim.
- 4–55 trials per strategy, 320–4096 samples per dataset, 1 MiB per CSV, estimated work budget capped at 1e9, 30s cooperative deadline (grading checks context). CPU/RAM hard isolation requires container/OS enforcement; no GPU usage. Work estimate is not a measured instruction count. Actual single-run time and max RSS logged separately and excluded from deterministic digest.
- Evidence: SHA-256 of exact source CSV bytes, engine executable and report (digest field blank when hashing), Go runtime/platform, experiment plan, lineage and metrics. New private directory and exclusive file creation; verification recomputes and compares JSON/HTML bytes. This is local same-binary replay, not R3/R4, WORM or cryptographic signing. Parent directory must be trusted, no shared writer. A failed write may leave an incomplete directory; never use it as valid evidence. Retain the executable and exact fixtures. Public report files can be viewed offline; no browser egress.

## Run
From `research/evolution-fabric`:
```sh
go test -race -count=1 ./...
go vet ./...
go build -trimpath -o /tmp/swp-evolution .
/tmp/swp-evolution run -out /tmp/swp-experiment-001
/tmp/swp-evolution verify -out /tmp/swp-experiment-001
```
Open `report.html` locally. For the historical dev.1 evidence, extract the original dev.1 release archive and use its Linux AMD64 binary: `artifacts/linux-amd64/swp-evolution verify -out ../../docs/releases/v0.9.0-dev.1` from this directory. Rebuilding with a different toolchain can change the binary fingerprint; verify a new experiment with its own executable. No production migration required.

## Remaining gates
Separate evaluator identity/process and one-shot private test sets, signed immutable durable ledger, real resource profiling, benchmark multiple seeds/domains, independent test protocol and statistical inference, islands/migration, Bayesian/MCTS where justified, model/World Graph integration, production UI integration, human approvals/shadow/canary/signatures, sandbox qualification. No generated code execution until isolation is independently validated.
