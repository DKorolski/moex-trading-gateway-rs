# MD/model separation: explicit operational entry — source review R0

Accepted library baseline: `bac69ea73cf3d6bdbe85a0e51a5ff139c136a1f1`.
Review input: `FINAM_MD_MODEL_SEPARATION_bac69ea73cf3_SOURCE_REVIEW_R1_RU.md`.
This is the next SOURCE slice, not a Linux release or activation permission.

## Explicit selection, no legacy fallback

Build feature: `models-bridge`. Four new commands:

```
validate-separated-imoexf CONFIG REFERENCE MAPPING SEED_CALENDAR SEED MODEL_DAY RAW_CALENDAR ENTRY_PLAN MODELS_PLAN MODELS_HISTORY MODELS_CONTEXT_CALENDAR
observe-separated-imoexf CONFIG REFERENCE MAPPING SEED_CALENDAR SEED MODEL_DAY RAW_CALENDAR ENTRY_PLAN MODELS_PLAN MODELS_HISTORY MODELS_CONTEXT_CALENDAR READ_ONLY_SECRET_FILE NEW_OUTPUT_DIRECTORY
validate-separated-usd-ri FROZEN_INPUT EXPECTED_SHA256
observe-separated-usd-ri FROZEN_INPUT EXPECTED_SHA256 READ_ONLY_SECRET_FILE NEW_OUTPUT_DIRECTORY
```

All commands belong to `finam-signal-shadow`. The existing IMOEXF input loader
and USD/RI exact frozen-input admission are reused. Validation is file-only,
opens no credential/client/network, and labels the selected separated mode.
Without the feature all four fail `models_feature_required`, never replay or
legacy mode. Old command names still select their original implementation.

Observe alone opens the explicit permission-checked credential and existing
AuthLifecycle, exact account and fixed GET-only instrument clients. Readonly,
account/expiry/WS auth semantics are unchanged. Fresh metadata/calendar, seed
cut at 00:00 MSK, start windows and new-directory admission remain mandatory.
No restart, prefix adoption, endpoint override, orders or DB0 surface is added.
IMOEXF and USD/RI may run as two independently admitted groups.

SIGINT/SIGTERM requests the root STOP and awaits the owned supervisor instead
of dropping the runner future. Child/writer/model joins keep their original
budgets. External independent STOP and cgroup exit verification are still
required in a separately reviewed execution package; no units are changed here.

## P2-R1-tail: allocation before fallible reuse materialization

In separated mode only, the blocking source writer owns both reuse allocation
and the durable `md_recovery_transport_reuse_allocated` event in one synchronous
step. It returns the original opaque Episode/Attempt. `transport_ready` and its
separate successful reuse event happen afterwards. STOP at that boundary leaves
an exact allocated attempt on the bound generation, NOT a subscription or READY.
The reader requires the allocation evidence; arbitrary generation jumps and a
successful Ready without materialization remain refused. Legacy reuse is unchanged.

Terminal STOP before initial bind is permitted only as an unbound, zero-canonical
source with actual joined shutdown/completion checks. It grants no EOD credit.
Native cuts cover STOP before bind, before first attempt, and after allocated
data-only reuse. Attempt/reuse cuts retain the peer's actual qualified prefix;
the initial-bind cut retains the unchanged seed prefix, without holding a
handshake past its real establishment budget to fabricate an observed prefix.

## Parent witness, result and failure boundary

The parent-issued opaque Pin remains non-deserializable. The entry saves that
actual object, run identity, source-config/account/manifest hashes and intended
process exit separately from `completion.candidate.json`. It never mints a Pin
from JSON, a digest or a file-only verifier. No such CLI verifier is added.

`parent-result.candidate.json` is explicitly `UNPUBLISHED_PARENT_RECORD`. Small
exclusive write, fsync, directory fsync and exact bounded readback must finish
within the ORIGINAL remaining STOP budget, checked with wall and monotonic
clocks. No rename/late cleanup can publish completion or upgrade a failed run.
Failure/late persistence returns error with no success receipt. A leftover
candidate alone is not a verified completion. Existing files are not overwritten.

Only after persistence does the parent emit a small stdout receipt binding the
run identity, exact parent-record hash/size, original stop witness and exit code.
The outer executor must retain that stdout together with actual process/cgroup
exit. Lost stdout/outer exit witness means no verified operational completion.

The receipt says `SEPARATED_JOINED_SNAPSHOT`, exit **2**. It is NOT matching
semantic readback, clean day, ALOR parity or successful model EOD. Full immutable
DB/semantic inspection is deliberately outside the STOP-critical export, using
the accepted matching reader and authentic parent authority in qualification/
review. The source native regressions still invoke that reader with the actual
in-memory Pin. There is no automatic clean/EOD or real-order authorization.

## Review and remaining gates

One cumulative diff relative to the accepted library. Numerical models,
parameters/fee/feedback, 2s delivery, recovery and terminal budgets, Cargo/lock,
broker, configurations, deployment and CI are not changed by this slice.
Source pins and final tests accompany the immutable ZIP. Intermediate failed
diagnostics are retained transparently, not counted as final PASS.

After source acceptance: exact Linux/amd64 build and native qualification
(ACK/artifact barriers, lineage g2/g3, terminal reuse, 23-Nov timing, >=4 reconnects,
three-source queue/SQLite/fsync latency), then separately authorized bounded
real observation and EOD. No provider, VPS, real credential, installed contour,
original 23-Nov HOLD or operational timer is touched by this source work.
