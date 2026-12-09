P0 delta: see [fresh evidence and blockers](releases/p0-qualification-delta/REPORT.md). The catalogue E2E now requires exit 101 plus the specific expected stderr diagnostic for invalid pin and scope; synthetic subprocess tests do not qualify the actual Rust runtime.

# Local preflight (pre-RC1.2)

From the extracted root, run `python3 scripts/qualify_local.py --out /tmp/swp-qualification-new` on Linux/macOS with Go, Node, Python and Bash available. Use a fresh output directory and disposable test environment with loopback port 8091 free. The local report has a separate `local_checks_passed` field and always sets `technical_gates_passed` and `production_release_authorized` false. It does not execute Rust, PostGIS, React build/browser, Docker, dependency audits or GitHub Actions. Retain the report and logs; do not treat them as CI attestation.

# Pre-RC1: mandatory qualification workflow

1. Verify the archive manifest before adding files to Git. Use a private repository; never commit production keys, tenant data or private experiment results. Push this version to a normal branch/PR (no force-push).
2. Automatic workflow: **release-qualification**. It calls the existing three diagnostic workflows as reusable jobs, plus tracked lockfiles, real browser and locked API-image jobs. Standalone diagnostic workflows are manual. The final `release_gate` must fail until every prerequisite succeeds. Download `release-gate-<commit SHA>` JSON and inspect all child job logs. This is technical evidence only, not a production release approval.
3. First push is expected to fail at least the lockfile gate: `Cargo.lock` and `web/package-lock.json` are absent. Download `rust-dependency-evidence` and `frontend-lockfile-candidate` from dependency jobs if generated. Review resolution, licenses, vulnerabilities and MSRV, then commit both lockfiles in a PR. Do not copy raw metadata or logs containing sensitive information. Rerun after changes. Never mark failure as success or bypass a gate.
4. Check exact commit SHA, Rust tests/fmt/clippy, PostGIS, real API tests, browser catalogue and token clearing, Docker image health/auth, research container boundaries and dependency audit. Require `release_gate` as a branch protection check once its name is visible. Use GitHub Actions settings and budget appropriate to your account.
5. Send repository URL and target branch/commit to enable inspection if the connector can access it. Passing gates do not establish production-grade security, scientific qualification or regulatory compliance.

Local commands after lockfiles and tools available:

```sh
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked -p swp-api
(cd web && npm ci && npm run build)
python3 -m pip install playwright==1.57.0
python3 -m playwright install chromium
bash tests/e2e/run_browser_catalog.sh
bash tests/e2e/run_api_image.sh
bash tests/e2e/run_qualification_docker.sh
```

Historical runbook below (workflow triggers superseded by the new entrypoint).

# GitHub qualification runbook

1. Use a private repository if the project is proprietary. Extract the archive and run `sha256sum -c MANIFEST.sha256` on Linux (`shasum -a 256 -c MANIFEST.sha256` on macOS). Manifest covers release contents, including optional ignored binary; it is not intended to match a Git checkout after changes. Never commit customer datasets, credentials or private experiment results.
2. In the extracted directory: `git init -b main`, `git add .`, `git commit -m "SWP v0.9.0-dev.6 qualification baseline"`, `git remote add origin https://github.com/<owner>/<repo>.git`, `git push -u origin main`. If repo already initialized, use normal branch/PR workflow; do not force-push. Enable Actions if disabled.
3. Inspect the workflows `ci`, `research-qualification`, `dependency-qualification` under Actions. Research and dependency jobs are separate from Rust/PostGIS, so failures in one do not conceal others. Download `rust-dependency-evidence` and `frontend-lockfile-candidate` artifacts. Review dependency resolution, licenses/advisories and MSRV; commit the reviewed `Cargo.lock` and `web/package-lock.json` in a PR. Until then resolution is not reproducibly locked across CI runs. Do not commit generated cargo-metadata or raw logs containing sensitive information.
4. Check every job, not just the workflow badges: Rust compile/test, fmt/clippy, PostGIS migrations, memory and DB E2E + restart, React build, both Go modules, research E2E/container mount, dependency audits. Record logs and exact commit SHA. Address all failed gates; do not set continue-on-error. Existing CI uses disposable DB and fixture credentials only. Browser E2E, restore, full threat model and load testing remain future gates.
5. Set branch protection on main and require all relevant named checks after first successful runs. Review Action/base-image pinning before production. No automatically applied dependency updates or generated releases.

For follow-up in ChatGPT, provide the repository URL (authorize GitHub connection for private repositories) and the target commit/branch; inspect Actions results before modifying code. A configured workflow is not an executed or passed workflow.

The research workflow also runs the legacy Go workers and uploads benchmark/profile summaries independently of Rust. Treat a generated lockfile as a candidate, not a closed release gate. The optional ignored Linux binary is not in Git; the original ZIP is the exact replay distribution. Preserve the ZIP and its checksum separately.

Dev.4 adds `run_trusted.sh` and separate custodian/grader mounts in the Docker gate. Never put actual keys, customer data or ledger pins in GitHub or Actions. Only disposable public demo keys are generated in CI; the packaged example contains no private keys.

Dev.5 adds `run_review.sh` and Node projection-parser tests to the research workflow. The public demo includes signed evidence only; never commit production keys, private datasets or real operational pins. Vite build and browser E2E remain separate gates.

Dev.6 adds a dedicated `rust-catalogue-api` job and `SWP_CATALOG_E2E=1 bash tests/e2e/run_review.sh` in `research-qualification`. The new Rust job compiles the API and exercises authentication, wrong scope/pin, exact bytes, disabled mode and restart. Inspect these results separately; the job is configured, not run here. Verify the Go race gate on CI: initial local parallel campaign timed out, all 56 tests passed on sequential retry.
