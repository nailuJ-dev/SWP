# ADR-0013 — Separate qualification from release authorization

Status: implemented configuration, pending actual CI qualification.

Use a same-commit reusable GitHub workflow graph with mandatory aggregate gate. Preserve independent diagnostics and generated lockfile candidate artifacts, but require tracked lockfiles for the release gate and locked image/browser builds. Never treat missing, failed, cancelled or skipped results as success. The gate emits a technical report, never a production authorization. No auto-tag, release, deploy, promotion or dependency commit. Keep production credentials and private data outside CI. Use explicit source-only Docker context, while deferring image digest and Actions SHA pinning until reviewed. Tradeoff: additional CI compute and dependency setup; bounded timeouts for new jobs. GitHub-hosted CI charges/quotas depend on the repository and account; avoid duplicate automatic workflows. No new runtime dependency.
