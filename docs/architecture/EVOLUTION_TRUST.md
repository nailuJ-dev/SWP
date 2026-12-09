# Trusted Evolution — v0.9.0-dev.4

## Boundary and contracts
The experimental engine remains Go and uses the standard library only. Q3 search and grading numerical procedures are unchanged. The new opt-in trusted protocol wraps Q3; legacy public research commands remain available and do not constitute authenticated evidence. No deployment, network endpoint, automatic promotion, production key or production database access has been added.

1. An operator provisions one authoritative local ledger directory (0700) per trust scope and policy epoch, on a private filesystem. Two Ed25519 keys are generated separately (0600 seed files); the selector receives neither. Keep role keys in independent administrative trust domains.
2. The operator constructs a policy containing scope, epoch and distinct public keys. The canonical policy SHA-256 must be pinned via an independent authenticated channel, not learned from the untrusted ledger. A policy pin is not a signature.
3. The custodian signs a one-use authorization binding the policy pin, unique run ID, sequence, previous receipt head, exact frozen-file SHA-256, three ordered dataset-file digests and executable SHA-256. The signed payload is domain-separated canonical Go JSON with an empty Signature field. A different role cannot authorize.
4. The grader verifies the pinned policy, authorization signature, input digests and current ledger head. It atomically reserves the next numbered directory using exclusive mkdir, persists the authorization and then recomputes Q3 (including public selection replay). A successful grade writes the exact JSON file; an evaluation failure writes a signed failure receipt without a grade. Either consumes that slot. A crash or I/O error leaves an incomplete slot that blocks further appends; do not silently delete it. Directory fsync and exclusive file creation are used on local Linux filesystems.
5. The grader signs a receipt binding the authorization hash and exact grade-file hash, or `failed_consumed` with no grade. The new head is SHA-256 of the canonical signed receipt. Only `graded_public_research_only` and `failed_consumed` are valid receipt statuses. Neither constitutes an acceptance or promotion decision. Record the new head outside the ledger on an independently trusted durable system before another authorization.
6. `trust-audit` walks up to 1024 contiguous slots, verifies both signatures, ordering, unique run IDs, grade-file integrity and the external head. It refuses gaps, incomplete slots, unexpected files, invalid keys, altered evidence and rollback relative to the supplied head. It does not recompute scientific evaluation: `verify-grade` is the separate same-binary replay step.

## Rotation and revocation boundary
New public keys require a new policy epoch and a new ledger, plus an independently approved policy pin. Archive the old policy/head and ledger read-only; they remain valid historic evidence, not current authorizations. Old signatures fail under the new pin. No online revocation service, monotonic global policy registry, cross-epoch cryptographic transition, certificate chain, trusted timestamp, key escrow, key zeroization guarantee or HSM integration exists. The operator must prevent old policies from being reused. No global one-shot guarantee across copied/cloned ledger directories or distributed filesystems. Independent custody of the active pin and latest head is mandatory; a privileged actor with both keys and external pins can replace the chain. This is tamper-evident local storage, not WORM or consensus. Filesystem ancestors and ownership must be controlled by the operator; symlink-resistant hostile shared-directory handling is not qualified. The CLI currently has no expiry/revocation deadline; one-shot means one local slot, not a time-limited authorization.

## Confidentiality
The included data are public historical examples, not genuinely confidential holdouts. The authorization includes dataset digests, which are sensitive metadata for private datasets; keep authorization and receipts in the client trust domain. Full grade JSON is private by default in real use. Role isolation is configured by separate read-only key mounts, no network, resource caps, nonprivileged user and read-only root filesystem in the Docker E2E. This gate was not executed here. A signature authenticates possession of a key and integrity of the committed evidence; it does not prove that the scorer is correct, a real-world identity is verified, a dataset is independent, a key was safely operated, or the execution environment was attested. No arbitrary code execution is supported.

## Reproduction
From repo root: `bash tests/e2e/run_trusted.sh` creates disposable keys and runs a two-entry signed ledger, negative tests and deterministic grade replay. Never commit real key files or customer experiment directories. `bash tests/e2e/run_qualification_docker.sh` also exercises role mounts when Docker is available.

The public demonstration in `docs/releases/v0.9.0-dev.4/public-demo/` has ephemeral example signatures only. Private keys were not retained or packaged. Copy the demo to a temporary directory, chmod ledger and its slots to 0700 (Git does not preserve directory permissions), then run the shipped binary:

```sh
D=docs/releases/v0.9.0-dev.4/public-demo
W=research/evolution-fabric/artifacts/linux-amd64/swp-evolution
T=$(mktemp -d)
cp -R "$D/ledger" "$T/ledger"
chmod 700 "$T/ledger" "$T/ledger/000001"
. "$D/pins.txt" # demonstration only: actual pins must be external and independently trusted
"$W" trust-audit -policy "$D/policy.json" -policy-pin "$POLICY_PIN" -head "$LEDGER_HEAD" -ledger "$T/ledger"
rm -rf "$T"
```
