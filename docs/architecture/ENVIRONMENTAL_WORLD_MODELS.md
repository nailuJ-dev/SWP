# Environmental World Models v0.8

## Scope
Local scalar environmental forecasting, a reference model for later evolution. No target tracking, learned spatial transition model, causal simulator, sensor tasking, neural foundation model or automatic world graph update. No external calls. Same worker archive and trust domain. The existing Rust API provides the optional loopback gateway.

## Algorithm
1. Validate units (absolute quantities only), source references, finite values, regular spacing metadata, timestamp and bounded sample/horizon counts. Caller is responsible for regular sampling and data availability at origin; no imputation.
2. Fit median adjacent drift on first half of series.
3. Compare persistence (last value) and fixed drift on the next quarter, chronological targets and earlier origins; ties choose persistence.
4. Freeze parameters; calculate absolute residuals on the last quarter, with horizon-specific earlier origins. At least 12 validation and 12 residual targets. Select empirical 90th percentile via nearest rank, no exchangeability guarantee. Serial dependence and domain drift may invalidate intervals. Physical clipping where applicable.
5. Estimate a single future horizon (1–24 steps), return point, empirical interval, comparison baseline, timestamps and evaluation counts. Optional additive scenario delta is sensitivity analysis, not a causal or probabilistic prediction.
6. Persist inference before return. Separate later observed-value evaluation compares to the sealed forecast with matched unit and target timestamp; no future observation timestamp accepted. Source claims are caller-declared and can be retrospective. The archive is local and hashes are unkeyed integrity checks, not signatures. No automatic decision or production promotion.

## API
Enable the local worker as in README. Inference: POST `/api/v1/models/infer` (worker `/infer`). Example JSON, with 100 observations generated explicitly (Python):

```python
import json
print(json.dumps({"sources":[{"id":"synthetic-history","sha256":"a"*64}],"forecast":{"unit":"degC","start_at":"2020-01-01T00:00:00Z","step_seconds":3600,"horizon_steps":2,"values":[10+i/10 for i in range(100)],"scenario_delta":2}}))
```

Optional explicit model ID `environment.scalar-forecast.v1`. `origin_unix` and `target_unix` are UTC seconds. `scenario_point` is separate from the empirical interval. Source hashes in example are placeholders, not actual hashes. The result is a Receipt with an ID, engine digest, payload digest and metrics.

POST `/api/v1/models/captures/{id}/evaluate` (worker `/evaluate/{id}`) with JSON:

```json
{"target_at":"2020-01-05T05:00:00Z","unit":"degC","value":20.3,"source":{"id":"synthetic-observation","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}
```

Returns a new immutable capture linked to original ID and SHA-256, with error, interval hit and persistence error. Observations must use the exact forecast target and unit. Repeated evaluations are allowed and create separate captures; callers must deduplicate for aggregate metrics. No write permission to World State. Evaluation input cannot be submitted directly to `/infer`. Replay via existing `/captures/{id}/replay` reexecutes captured arithmetic with the same binary; it does not re-fetch the original forecast, model sources or measurements. Original forecast integrity was checked before evaluation capture. Preserve old binaries and isolated archives.

## Known limitations and promotion gate
See historical CO2 benchmark: experimental model is worse than persistence on MAE at all three horizons. Do not promote it as a superior predictor. Future evolution must use untouched independent holdouts, account for dependence, compare against persistence and seasonality, and require explicit approval. Current runtime has no global graph snapshot or verified link to World Graph observations; predictions remain separate records. No neural inference/training or cross-modal world model is implemented. No claim of R3/R4.
