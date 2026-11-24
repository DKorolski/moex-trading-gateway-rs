# FINAM MD/model separation — implementation contract

Baseline: `10e74757a8786ad6aa0e771ffb199cf2a0fcbb77`.
Architecture scope: accepted review supplied on 23 November 2026.

## Required behaviour

One shared policy serves IMOEXF, USDRUBF and RIZ6, but each instrument keeps
its own physical owner, generation, recovery state and model completion.
Numerical kernels, strategy parameters and virtual execution policy do not change.

The MD producer owns a durable, read-back canonical frontier. Each consumer
owns a separate durable cursor. The producer may collect after that consumer
has become INCOMPLETE. A model transaction and its exact readback precede
consumer acknowledgement; redelivery after a crash must not repeat a model
effect. A source append never means a model callback has completed.

Transport recovery and model admission have independent clocks. The initial
profile is a 600 s physical recovery ceiling, exponential backoff
1/2/4/8/16/30 s with +/-20% jitter, and no lifetime three-episode limit.
Flapping does not reset the accumulated physical recovery budget without
durable canonical progress. A subscribed quiet connection is not charged as
a physical outage merely because no new DATA arrived. Handshake + SUBSCRIBE
send is not a provider BARS ACK, prefix proof, or MODEL_READY.

The model still has its own approximately 2 s LIVE delivery budget and strict
EOD. A model deadline makes only that model INCOMPLETE; it does not grant a
late LIVE signal and does not kill healthy data sources. A genuine shared
writer/database/account-identity failure stops the affected group. Operator
STOP and EOD cannot be extended by reconnect.

## Regression boundary

Replay the 23 November timing: two Close events at 08:25:17, resubscriptions
at approximately 08:25:18, recovered USD, RI pong but no qualified DATA by
08:26. RI stays PAUSED with its eight model inputs and saved state unchanged.
The next label is 08:20, closing at 08:30; only its own delivery deadline can
make that model INCOMPLETE. USD and IMOEXF proceed independently.

`fixtures/recovery/usd-ri-20261123-clock.json` pins the observed fault,
subscription and pong clocks to result ZIP SHA-256
`4ef5304a18335127ae21ab784c76e474987126b05d29cbce18d10dd8ee3d5bf4`
and its exact control-journal member hash. The archive was retrieved read-only
and verified locally. This is a timing projection, not raw-price replay:
market payload/model-state tests use declared fixtures, and the ninth bar
after the original terminal is explicitly a synthetic acceptance branch.

Required fault cases: >=4 successful reconnects, flapping without progress,
auth expiry versus identity mismatch, exact append response loss, crash after
model SQL commit but before cursor acknowledgement, prefix conflict, and
STOP/EOD during recovery. No synthetic missing candles or historical LIVE
promotion is permitted.

## Work boundary / acceptance

The first increment supplied the lifecycle core and independent durable
frontiers. The second adds native source-only Coordinator adapters for BOTH
`PreparedModels::into_separated` (IMOEXF) and `Prepared::into_separated`
(USD/RI). Neither creates the old close-fill observer as an MD prerequisite.
`SourcePublication` deliberately has no model-result timestamp.

Consumers use opaque prepare/apply/ack claims: no ingress lock survives into
the numerical computation. A model mutex held by a consumer does not block
native MD append/readback/advance. Repeated exact ACK is readback only; foreign
inbox claims are rejected. Only tagged pre-persistence model staging failures
are local. Unknown SQL/readback errors, poisoned shared stores, account/auth
validation and common clock failures remain group faults.

Native capability tests cover all three instruments, plus a real async writer
and in-memory WebSocket pump with handshake/SUBSCRIBE/DATA/STOP/join. These are
synthetic fixture DATA/clocks, not FINAM observations or Linux qualification.

The third increment integrates independent recovery into the actual serial
network driver, selected ONLY by native `into_separated` composition, not JSON
or an operational CLI flag. The MD path has a 600 s accumulated physical
ceiling, jittered capped backoff and deadline-bounded REST request renewals.
Generation, episode, attempt and REST ordinals are checked u64 counters.
Quiet SUBSCRIBE time is bounded by run/EOD, not the old 45 s episode. Model
deadlines remain unchanged and cannot be extended by a REST renewal.
Legacy V8 CLI/readers retain 45 s / three episodes / four REST reads and keep
rejecting out-of-profile evidence. No legacy evidence is silently upgraded.

Current-owner DATA plus opaque native resolution and exact durable-prefix
reread restore source READY without an extra M10. Every committed slot must
match the native source receipt and immutable inbox readback. Prefix-only
revalidation does NOT reset the physical/flapping budget. Expired model
deadlines are not resurrected: an unacknowledged exact result stays retained
without duplicate effects or late LIVE promotion. A pong, SUBSCRIBE send or
unverified history alone cannot restore READY.

The actual socket/writer fixture covers four successful physical reconnects,
quiet intervals beyond the old 45 s bound, and an exact unacknowledged model
result. It confirms unchanged model output and canonical/consumer frontiers.
Frame Close and provider CONNECTION_CLOSED diagnostics retain only allowlisted
identity, time/code, reason length and hashes, never provider reason text,
raw subscription keys or tokens. This is NOT a real FINAM soak.

The fourth increment adds an explicit library supervisor. One numerical worker
per admitted group owns model delivery; duplicate external consumers are fenced.
It services source cursors without numerical/SQLite work in the network event
loop. Each source still has its own native actor and model deadlines. Model
failure does not close a healthy peer or its MD feed.

STOP uses one UTC/monotonic anchor. Source tasks and the numerical worker must
actually join inside the admitted stop budget before any final file inspection.
An unjoined/failed writer leaves completion absent, not a fabricated clean
shutdown. A retained worker may join later for resource cleanup; this NEVER
reseals or upgrades that bounded attempt. At EOD the parent does not overwrite
the native actor's EOD trigger with a racing operator STOP. No extra market
callback time is granted.

After source/model joins a bounded artifact writer STAGES pins of the manifest,
canonical inbox, model SQLite and control log. It can write only an unpublished
candidate. The parent issues an opaque out-of-band Pin only after actual artifact
task join within the same STOP budget. No completion.json is published.
The new read-only component verifier independently
reconstructs model SQL, checks source append/readback/advance and consumer
ACK-last, original receipt bytes/OHLCV/clocks, returned source facts and stop
witness. It rechecks all byte pins after inspection. Model-day/EOD results are
reported per instrument/arm, not as an aggregate pass hiding an expired peer.
File-only results remain serialized component evidence: they grant no native
admission, operational restart, observed clean session or ALOR parity.
Control files and the matching reader share a 128 MiB bound; one record stays
bounded at 2 MiB.

The owned, validated immutable manifest SHA is cached; no mutable checkpoint
or model verdict is cached. Delivery-prefix readback still checks EVERY
historical input/outcome, in one coherent SQL snapshot. The actual latest arm
checkpoints are validated once per snapshot rather than re-read for each old
ACK. Existing generation, latest-checkpoint, result-link and corruption checks
remain required. This avoids cumulative repeated work in the numerical lane
without changing a strategy or extending its delivery deadline.

The fifth increment re-admits the exact calendar inputs, not just the reported
calendar digest. It binds the IMOEXF source config/model plan and the existing
USD/RI preparation contract to the manifest, entry and actual SUBSCRIBE clocks,
required inventory, raw schedule, mapping and EOD. Original request/receive
timestamps are not retimed. Only the already admitted ordinary 101-slot day is
supported; unknown/short/contradictory calendars remain refused.

The matching reader checks physical subscription generation/auth lineage,
retained original REST bodies and selected M1, WS bounds and source digests,
historical request/selection witnesses, actual HTTP completion/drain receipts,
recovery original-fault/ordinal/Ready witnesses and native shutdown linkage.
Recovery counters in this reader are u64, not the legacy three-episode/u8
contract. Publication/readback/advance/ACK timestamps must be causal as well
as correctly hash chained. Unknown source control records are refused.
All these checks are file-only component verification, not provider signatures
or reconstructed native physical ownership.

The joint local fixture uses two admitted groups (independent IMOEXF SQL and
USD/RI SQL) under one root STOP, the actual async drivers/writers, and numerical
threads on one declared synthetic clock. It generates 2 November prices/seeds;
the 08:25:17 incident time offset is a projection, not a retimestamped FINAM
session. After two Close events RI has only a quiet subscribed transport at
08:26:18. Its eight exact inputs/results/states stay unchanged while USD and
IMOEXF process the ninth M10. Only the RI delivery deadline closes that model.
A separate account-fault case cancels all three. Neither case claims EOD.
The earlier exact 23 November clock fixture, native four-reconnect tests,
flapping/auth/integrity/STOP tests and SQL-before-ACK crash tests remain part
of the same source evidence; the joint fixture does not replace them.

Rehashed source-control negatives remove/change calendar evidence, break
subscription auth/generation, forge agreeing HTTP totals without new receipts,
alter final source count, move ACK before its causal source or add a foreign
instrument. Correct outer hashes cannot make those records pass.

The new supervisor is NOT wired to the operational CLI. The source-review
target is the explicit native library composition and its matching component
reader, not an executable/installation acceptance. A separately reviewed
operational entry adapter is still required before the new composition can be
launched; the existing CLI continues to use its accepted legacy contract.
Prefix/EOD candidate readback alone is not operational qualification.
Then one source review, exact Linux release, native smoke and bounded real
recovery test precede a joint execution package. No extra design-only gate,
new Redis contour, or generic gateway framework is required.

The stopped 23 November run and its evidence remain immutable. No automatic
restart, installation or full-day run is authorized by this source document.
24 November is not a committed start date. Session credit remains per model
and instrument, based on real EOD/input quality; historical replay is not an
observed clean session or current ALOR parity.

## R1 corrections after independent source review of d6abd583

Attempt assignment and successful subscription are distinct frontiers. A failed
attempt before SUBSCRIBE consumes its assigned generation. The reader checks
exact episode/attempt preparation, failure and bound lineage, not SUBSCRIBE
count or merely an increasing generation. Reused data-only transport is an
explicit native event; it invents neither a new generation nor a SUBSCRIBE.

Canonical inbox schema v2 stores an ACK intent/outbox atomically with its
delivery/cursor. The intent captures the short native generation/revision fence
and the ORIGINAL deadline. No physical gate is held over SQLite/fsync. Actual
ACK commit plus exact readback completes before a second short native fence
captures completion clocks and reconciles the already durable cursor. This is
the authoritative qualification point, not a precommit guard timestamp.
Qualified completion advances the lifecycle at that point; Close/STOP/late or
ambiguous completion is explicitly terminal/nonqualified, never a late LIVE
delivery. The immutable outbox outcome records that fact; its later persistence
and optional control-log materialization are not a second model admission.
If a crash loses the outcome, the pending durable ACK remains nonqualified.
The model SQL result is never repeated or rolled back to hide the ACK.

The reader distinguishes durable consumer slots from qualified consumer slots.
Missing materialization of a durable outbox fact cannot invalidate a healthy
peer. Missing/pending or terminal outcomes cannot grant semantic EOD, READY or
restart. Old R0 inbox files are not migrated/adopted by this source change.

The artifact worker has no final-publication authority. It may leave
completion.candidate.json marked UNPUBLISHED_CANDIDATE, including on timeout or
parent cancellation. Only the parent can construct the non-deserializable Pin,
with a STOP witness sampled AFTER artifact task join. Late cleanup never issues
a Pin or an official completion marker; there is no filesystem publication step
after that parent decision. A candidate digest by itself is not an authority.

Producer log/fsync IO is outside the physical continuity gate. A short native
advance is followed by durable event IO, then a short lifecycle reconciliation.
If Close/STOP wins while IO is delayed, the native/source fact is retained,
without granting model readiness or another callback.
