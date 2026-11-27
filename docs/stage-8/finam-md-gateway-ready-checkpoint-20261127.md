# FINAM MD-only: Git and operational checkpoint, 27 November 2026

Update after completion: original result is **HOLD_OR_PARTIAL**, not accepted.
Data/rotation and identity-bound journal STOP are observed, but the strict exit
witness failed after manager GC. See [the focused result/correction](finam-md-exit-witness-r1-20261127.md).
The startup-time PENDING observations below are retained as history, not rewritten
into a successful result. The R1 correction has not been installed or activated.

## Accepted identities

- Source: `bb6ccc96690e09d50897a2a55ccd4b36feaece3d` (source/release ACCEPT retained).
- Production Linux/amd64 ELF SHA-256:
  `4f02d2ebdfcb5c86190af1e445dbc26017d1727f48d54d06f1ae310b886906e6`.
- Execution run: `md-gateway-20261127-r0`.
- Accepted ZIP: `FINAM_MD_GATEWAY_START_ON_READY_EXECUTION_20261127_R0.zip`;
  SHA-256 `bb1c3cdd4bfbe7cdfa42220fa873b0fe510ca6724c059e87c04e9491bb3e70ad`.
- Execution manifest SHA-256:
  `799940726fe36267aa4c20e5dd436a368ab14e041bee8e2da5cdbb286e2ae94c`.

The [independent execution review](reviews/FINAM_MD_GATEWAY_START_ON_READY_EXECUTION_20261127_R0_INDEPENDENT_REVIEW_RU.md)
accepts that exact package/date, not a later generation. The 26-Nov R1 technical
acceptance remains historical; its execution date is expired and cannot be armed.

## Observed operational state, not a completed result

After explicit owner approval, the exact accepted package was installed and
armed once. Fresh checks passed: readonly/exact account/real expiry, original
three-instrument Schedule, host/clock/headroom, protected baseline and production
check-config. Timings were frozen after readiness, before either service started.

All times below are **27 November, Europe/Moscow**:

- Dedicated Redis started at 10:36:00.420, separate instance/namespace, port 17379,
  DB15; not DB15 of a previous Redis and never DB0.
- Gateway launch confirmed at 10:37:00.321, one invocation; UID999/capability and
  exact ELF checks passed in the accepted launcher.
- At the 10:38:35 snapshot, IMOEXF, USDRUBF and RIZ6 each had handshake,
  subscription binding, resync completion and READY. Each had one newly observed
  closed WS M1 retained in Redis. No SOURCE_HOLD, SECURITY_HOLD or TRANSPORT_LOST
  was present in that snapshot. Historical M10/bootstrap is not live credit.
- Normal STOP is scheduled for 11:21:30, emergency for 11:21:55, absolute H 11:22.
  Independent exact-date systemd timers were active before first START.

**The bounded result is still PENDING at this checkpoint.** These observations
do not prove timely STOP, auth rotation, natural recovery, completed M10 coverage,
EOD, clean session, model readiness or ALOR parity. H must not be extended to
compensate for startup; there is no automatic retry, adoption or next-day rollover.

An auxiliary upload-driver status-print error occurred before installation
dispatch. Read-only inspection confirmed no installed generation, unit, timer or
runtime. The exact staged package/approval was reverified, then accepted install
and arm were invoked for the first time. This was not a second consumed runtime
attempt, and no accepted package bytes were modified. The driver failure and
first dispatch receipts remain in local operation evidence, not Git.

## What is versioned

[deploy/finam-md-gateway](../../deploy/finam-md-gateway/README.md) retains the
20 accepted text sources/configuration files byte-for-byte plus public identity
metadata. Its 76 offline tests pass; all 20 copied text SHA pins match the accepted
package. The original package's ten unit previews passed Linux/amd64 syntax;
that is not a new native lifecycle qualification of the Git copy.

ELF, ZIP, deployment manifest, private/runtime files, access tokens, raw VPS
snapshots, journals, AOF and heavy build evidence are intentionally excluded from
this new Git checkpoint. Existing historical tracked fixtures are not rewritten.
Package approval/installation authority is not manufactured by a Git commit.

## Diagnostics and boundaries

The accepted review's residual recovery-label P2 is nonblocking: the summary
predicate does not itself require the attempt event. If a natural loss occurs,
review the original causal chain and matching retained WS generation, not one
recovery boolean. No forced disconnect is required for this first smoke.
`m10_timely_rest` means checked_at inside the observation interval, not a 2s SLA.

The active architecture is FINAM -> independent MD gateway -> dedicated Redis.
Shadow consumers, model executions and real orders are not attached to this run.
P0, legacy contours, DB0 and order dispatch remain outside its modification scope.
No strategy/feedback/Rust/Cargo/ELF/canonical CI changes were made for this checkpoint.

## Git synchronization decision

Fresh `git fetch origin` completed on 27 November. Before this checkpoint:

- `main` and `origin/main` both pointed to `ab0235a753d7b14f13337506b8b659f0452d3661`.
- Compared with accepted source `bb6ccc96`, origin/main had one unique merge
  commit and the source branch had 86 unique commits. This is not a fast-forward
  synchronization of current local main.
- `origin/sync/accepted-shadow-20261121` was at
  `bec0238e061f249066417e024c55dc5ca1ca5355`; the later separated/MD source slices
  were local on the MD source branch, which had no upstream.
- On unmodified `bb6ccc96`, the read-only current-tree authority check failed
  with `production file-count drift`. This predates the new wrapper/docs commits;
  source acceptance is not a claim that the current governance manifest is fresh.

The new commits use a separate branch based on accepted source. The old dirty
primary worktree is preserved and excluded. No force push, rebase, history rewrite,
main merge, authority repin or CI-policy change is part of these commits.

Defer main publication until the bounded result is known and the already-accepted
tree/current authority metadata are reconciled through the existing narrow review
workflow. Preserve history when integrating the main-only merge. A feature-branch
backup need not wait for a smoke result and would not trigger this repository's
current CI push rule (main only), but no push is performed by this checkpoint.

## Next sufficient work

1. After 11:22, collect the public bounded result, original clocks, per-instrument
   M1/M10 and auth/reconnect lineage, Redis readback and pre-H STOP witnesses.
2. Submit that actual result for focused review; do not relabel this pending note
   or historical bootstrap as a completed result.
3. Reconcile accepted-tree governance metadata and synchronize Git logically,
   without putting operation archives or private inputs in the repository.
4. Separately agree the necessary MD EOD/restart/soak checks; then attach one
   independent shadow consumer/checkpoint before the others. No new mandatory
   20-session paper requirement or gateway recovery framework is introduced.
