# Current status — FINAM migration / ALOR parity

## Reviewer transition / managed-update ACCEPT — 2026-12-03

Start with the [full project handoff](handoffs/2026-12-03-engineer-transition/README_RU.md).
Operating9b0fd7d4 has SOURCE/RELEASE and managed-update PHASE B RESULT ACCEPT.
One selective IMOEXF:60 ACK and one START resumed continuous-v1; nine canonical
prefixes and Redis identity preserved. Latest accepted saved snapshot03-Dec
21:32:48.797MSK: three M1 READY/fresh WS, three M10 CURRENT, empty holds,
auth generations1/2/3. This is retained evidence, not a fresh handoff-time probe;
EOD/night/next-session readiness is not inferred. Leave gateway running.

Receipt2fc94716 received CHANGES REQUESTED(two P1/conflict P2). Correction1297708a:
49 gateway unit/29 explicit Redis gates/42 Python plus broker/fmt/clippy/portable
PASS; independent R1 SOURCE REVIEW PENDING. Not released/installed; receipt
disabled. Consumers/models/orders/maintenance/rewrite/export/trim/DB0 CLOSED.
Calendar rev1 expires10-Dec00:00MSK; rev2 DRAFT_NOT_CLEARED, fresh official review
by08-Dec and separate permission required. Old ROOT_CAUSE_UNPROVEN/HOLD unchanged.

This handoff branch adds documentation only over frozen1297708a. Main remains
historicalab0235a7; inherited governance drift requires separate reconciliation.
Git publication is not main merge/CI PASS/runtime authority. The entries below
retain their own historical as-of and do not describe the post-update runtime.

## Historical pre-managed-update REST-resync checkpoint — 2026-12-03

FIRST START ACCEPT for source `79831a02` remains; the operating gateway is
RUNNING DEGRADED with the original IMOEXF:60 PROTOCOL HOLD. Independent
observation evidence accepted: one process, consistent M10 prefixes and healthy
peer isolation. The original IMOEXF failure and the older RI failure remain
ROOT_CAUSE_UNPROVEN, not one established incident.

The [focused REST-resync diagnostic candidate](stage-8/finam-md-rest-resync-diagnostics-20261203.md)
preserves typed fetch/admission rejection evidence, strictly allowlisted temporary
recovery,600s/2s and canonical/calendar/dataset fencing. Targeted local Rust and
loopback/Redis gates are the source acceptance evidence; SOURCE REVIEW is pending.
No VPS patch/restart/re-init/acknowledge, Redis/ACL change, models or orders.
After SOURCE/RELEASE acceptance: separately approved managed same-dataset update,
Redis left running, targeted IMOEXF:60 acknowledge only under separate authority.
Maintenance/rewrite/export/trim/DB0/consumers remain closed. Long-term readiness
and consumer delivery<=2s are not accepted. Calendar revision1 expires10 Dec00:00MSK.

Earlier dated entries below are historical checkpoints, not current readiness.

## MD-only result and exit-evidence correction — 2026-11-27

The R0 bounded run completed with original status **HOLD_OR_PARTIAL**. Data and
identity-bound journals show stable three-instrument delivery/auth rotation and
normal STOP before H, but post-STOP manager snapshots lost historical exit fields.
The strict proof failed and old analysis consequently reported misleading zero
observed-bar counts. Raw result/evidence and the installed R0 are unchanged.

A separate [exit-witness R1 source correction](stage-8/finam-md-exit-witness-r1-20261127.md)
adds root/cap0 ExecStopPost recording and binds it to independent pre-H subtree
proof. It keeps unknown exit bounds distinct from zero market data. Candidate
95/95 and accepted R0 76/76 offline tests PASS, ten unit syntax checks and a local
Linux cap0 filesystem probe PASS. Native hook lifecycle/source review are pending;
this is not an execution package, deployment or acceptance. No new VPS/FINAM call,
restart, Rust/ELF/strategy/CI change, push or main merge in this correction.
Main still requires reconciliation of the pre-existing authority drift.

## Historical MD startup checkpoint — 2026-11-27 10:38 MSK

Accepted source/release: `bb6ccc96690e09d50897a2a55ccd4b36feaece3d`.
The exact 27-Nov start-on-ready execution package is independently ACCEPTED and,
after explicit owner approval, installed/armed once. Gateway started at 10:37 MSK;
at 10:38, IMOEXF/USDRUBF/RIZ6 each reached READY and retained a newly observed
closed WS M1 in the dedicated Redis. Normal STOP 11:21:30, absolute H 11:22 MSK.
The completed bounded result is **PENDING**, not accepted by this source checkpoint.

The accepted wrapper's text sources and 76 offline tests are now versioned under
`deploy/finam-md-gateway`; binaries, archives, credentials and raw operation
evidence are excluded. No Rust/strategy/ELF/CI change or live-order authority.
Shadow models are not attached to this MD-only run; P0/legacy contours/DB0 are
outside its modification scope. Residual recovery-label P2 requires raw causal
lineage inspection if a natural reconnect occurs, not another pre-smoke source slice.

See the [dated operational/Git checkpoint](stage-8/finam-md-gateway-ready-checkpoint-20261127.md)
for exact identities, limits and next steps. Main publication is deferred until
the smoke result and reconciliation of the pre-existing authority file-count drift.
No main merge/push is claimed. Earlier entries below are historical checkpoints,
not the current readiness decision.

## Historical source checkpoint — 2026-11-19

Accepted USD/RI managed library baseline: `545b832f`. Executable/input
R0 `1a843321` is CHANGES REQUESTED. This branch contains the pending R1
correction for B1–B4 plus the A1 continuity/native-advance race.
See [correction map](stage-8/usdrubf-ri-executable-input-glue-r1-20261119.md)
and [current CLI/input contract](stage-8/usdrubf-ri-executable-input-glue-20261119.md).
Exact candidate identity is the outer SOURCE_MANIFEST + commit object.

This is not a source acceptance, Linux release, deployment, current VPS
snapshot or clean-session/ALOR-live-parity claim. New USD/RI operational
surfaces, FINAM execution and real orders remain closed. Full-day EOD/seal
is a later slice before counting complete sessions; no new session-count
requirement is adopted. General system audit coverage remains partial.

The following dated entries are historical, not current candidate readiness.

## WS-primary review candidate — 2026-11-04

This isolated R2 snapshot implements the WS-primary R0 source contract, with the
remaining R3/P2 correction to the 2026-11-04 SOURCE HOLD on R1 tree
`f3466825d72257829368d593b0d0e55849d71c7b`, against
accepted predecessor tree `73ac00b63b792d3e812b70846c64c7788e55190a`.
It is NOT an accepted replacement, published main commit, Linux release or
operational activation. Exact candidate identity and final extracted-source
reproduction receipts are in the outer review package, not the inherited
`handoff-commit.txt` / historical handoff evidence below.

Start with [implementation progress and remaining qualifications](stage-8/finam-ws-primary-implementation-progress-20261103.md),
[the R0 contract](stage-8/finam-ws-primary-review-and-tz-20261102-r0.md),
and [entry/export semantics](stage-8/finam-ws-primary-entry-and-export-20261103.md).
The T01–T40 mapping is local evidence inventory, not independent acceptance.
Strategy baseline07 BO-only/no-riskgate and close-fill policy are unchanged.
Historical fixture parity is not current ALOR operational parity.
Reviewer closed R1/P1, R2/P1 and R4/P2 in the R1 delta; the R1 snapshot itself
remains SOURCE HOLD because of R3/P2. R2 keeps elapsed-but-unassessed timer actions
and adds intra-command IO-clock regression coverage. See the
[R2 correction map](stage-8/finam-ws-primary-r2-due-cursor-20261104.md).
This is a developer correction pending independent re-review, not SOURCE ACCEPT.

No VPS state was queried/changed by this source work. New source installation,
FINAM execution/POST/DELETE, real orders, Redis/DB0 and runtime-live remain closed.
The CLI is single-runtime; bounded same-config cohort library tests do not open
aggregate multi-journal EOD/restart qualification. New native/cgroup/FINAM
qualification remains a separate post-source-review step.

## Retained predecessor status (historical, not current candidate status)

Status date: 2026-10-12.

Latest release review (`45a3f1b`): **HOLD**, one installer P1; source/native
acceptance retained. Local installer-only correction is ready for focused
re-review: parent fsync on exact-bytes retry (apply and rollback), incomplete TX
mkdir durability, and reader identity checks excluding atime. All 23 Linux
filesystem tests PASS; the same four new tests reproduce the old defects.
Before/after source-bound logs are retained, not a new power-crash claim.
Packaging distinguishes the original qualified spec from the corrected candidate;
the original native result and its spec hash are NOT rewritten. Five production
ELFs, units, helpers, baseline and executed native support bytes are unchanged.
Offline checks PASS: native/helper+continuity28, runner15, builder9, templates10.
This correction performs no VPS contact, signing, installation, native rerun,
rebuild, activation or GitHub push/merge. Release/stopped-install acceptance is
still pending independent review. O2 accepted; operational O3 NOT_RUN.
Next: focused installer/package review -> separately permitted stopped install
with fresh preflight -> installation evidence -> separately permitted bounded O3.
See the [release correction record](stage-8/stage8b-p1f-o3-readmission-release.md).

The following native qualification is retained unchanged, not rerun or expanded.

Latest native readmission qualification: **PASS / NOT OPERATIONAL O3**.
After the retained 10:06 MSK failed attempt, only the disposable input helper
was corrected/rebuilt at `d26c02a` (fixture marker `SYNTHETIC-O3`), with a real
production-constructor regression passing locally and on native release.
The five production ELFs remain those built from accepted `5df1c88`; bootstrap
and unit templates are unchanged. One newly owner-permitted repeat at 10:36 MSK
passed signer/bootstrap/start/stop: stable UID987 child, `GRACEFUL_STOP` in
0.461s, child exit0, signer terminal exit70, no restarts or surviving identities.
The schedule credential was explicitly removed from tmpfs; both disposable
containers and public staging were removed. No automatic retry or timer.

Protected postflight at 07:37:31Z matches installed bytes/config, P0 and previous
transactions/history; O2 remains COMPLETED/1/26, P1 stopped and host DB15 empty.
The unified release/authority/seven-slot stopped-installation candidate is for
independent review. Installation, operational O3, DB0, FINAM execution and real
orders remain closed. Next: review -> separately permitted stopped install ->
installation evidence -> separately permitted bounded O3. New evidence has 72
command records; focused tests pass (native/helper 20, runner 15, builder 9,
templates 10, authority negatives 45). Retained 19 installer tests are filesystem
tests, not a new SIGKILL claim. No full CI/full Rust rerun is claimed. Details
and handoff procedure are in the
[readmission release record](stage-8/stage8b-p1f-o3-readmission-release.md).

The following preparation summary retains the 2026-10-11 checkpoint; its
future tense and no-key-transfer statements are historical, not current.

Current source baseline: **SOURCE ACCEPT**
`5df1c88299bbb7f1a70b709d3c01e2cf0a09d08c`, per the
[independent focused review](stage-8/reviews/REVIEW_5df1c88_O3_SOURCE_ACCEPT_RU.txt).
P1-O3-R01 and P2 weekend coverage are CLOSED. This is not release,
installation or operational O3 acceptance. The
[unified readmission release preparation](stage-8/stage8b-p1f-o3-readmission-release.md)
is in progress. Five native Linux/amd64 production ELFs from accepted source
are built and hashed; the temporary build resources were removed. Read-only
postflight matches the accepted VPS state. The seven-slot stopped installer is
prepared locally: 19 Linux filesystem tests pass; this does not execute ELFs
or systemd. Two separate qualification helpers are also built from accepted
source; fixture support is not included in the production installation slots.
Their temporary build resources are removed; postflight at 06:48:36Z matches
the accepted VPS state. Dynamic systemd qualification in a weekday window and
the sealed review package remain pending. The manual qualification runner and
public nine-file input set are prepared offline; 11 runner tests pass, including
weekend refusal before SSH/key access. No automatic launch is scheduled; no key transfer,
signing or installation occurred. No new Rust/Cargo/template/CI semantics
are requested.
The accepted source branch through `5df1c88` is now published to `origin`;
local `main` matches `origin/main` at `ab0235a7`, without an O3 merge.
Sunday 2026-10-11 remains outside the existing fixture admission window.
Next manual calendar candidate is 2026-10-12 around 10:06 MSK, subject to fresh
preflight; no unattended launch is arranged. The historical release packager
is still bound to `fb1ceb3`; readmission packaging/verification must be completed
against the new native result, not relabelled from earlier success.
Next: exact release/authority/install evidence, separately permitted stopped
installation, then separately permitted bounded O3. O2 remains accepted
COMPLETED/1/26; operational O3 remains NOT_RUN. O4 WS/reconnect/freshness/EOD
and multi-session ALOR parity follow O3; FINAM execution remains closed.

The entries below retain earlier work and verdicts chronologically; they do
not supersede this source acceptance.

Historical correction: review of `7cf760c` was **SOURCE HOLD** for P1-O3-R01
(existing pre-append proof missing retry fsync). The local correction adds a
common file-sync/parent-sync/exact-reread boundary, targeted interruption/fault
tests and P2 weekend-coverage wording. This remains a source re-review candidate;
it does not independently close the finding or authorize release/installation.

Latest local work: [O3 fresh paper admission and observation catch-up](stage-8/stage8b-p1f-o3-readmission-source-correction.md)
implements the narrow source-only assignment following the accepted diagnostic.
The historical O2 admission stays expired and unchanged; each new O3 decision
gets separately bound Stage4 → Stage5C synthetic permission. Its exact retained
proof is committed with RequestAccepted/S1 and carried through S_ack/S_truth.
New work and journal-ahead replay have distinct freshness rules and counters.
This is a source review candidate, **not independent acceptance or permission
to install/run**. Retained local test results and limitations accompany the ZIP.
O2 remains accepted COMPLETED/1/26; operational O3 NOT_RUN. No VPS changes,
operational signing, push/merge, CI, DB0 or FINAM access were performed.
Authority pins are deliberately unchanged pending source acceptance.
The dated entries below retain their original historical status.

2026-10-09 current: `0e89208` release and actual stopped installation evidence
are independently ACCEPTED. Owner-authorized O3 preparation stopped before
activation: the inherited supervisor Redis-manifest pin does not match the
current no-riskgate/V4 identity. The [config-only correction candidate](stage-8/stage8b-p1f-o3-config-binding-correction.md)
changes one field and records old→new outside immutable O2 authority history.
No production Rust/Cargo/ELF/template change or new bootstrap is needed.
Fresh diagnostic snapshots retained COMPLETED/1/26, exact root/receipt/history/P0
and empty DB15. Correction is NOT INSTALLED; O3 remains NOT_RUN. Next review:
config-only transition/local regressions → separately permitted stopped apply
→ fresh bounded O3. No remote effect, push/merge or GitHub CI in this correction.
Earlier dated entries are historical, not a claim that O3 is still uninstalled.

2026-10-09 latest: O3 source `fb1ceb3dac40b365d0d23983af788ca1c9c72907`
is independently **SOURCE ACCEPT / P1-O301 CLOSED**. The next deliverable is
the [unified release/authority/stopped-installation candidate](stage-8/stage8b-p1f-o3-release-installation.md).
Native Linux amd64/systemd 255 **isolated start/stop qualification now PASS**:
one child UID/GID987, no effective/permitted/ambient/inheritable capabilities,
NNP1; GRACEFUL_STOP in 0.493s, child exit0, no restarts or surviving processes.
Narrow supervisor template correction: `User=root` -> `User=` (system-manager
default root); capability bounds, NNP and sandbox retained. Signer terminal
exit70 is recorded honestly, not masked. Rust/Cargo, all five release ELF bytes,
installer and CI/authority policy are unchanged from package `e7f8599`.
The owner-authorized test used the selected generation-2 schedule credential
in disposable container tmpfs; deletion and container removal are recorded.
Full accepted-host snapshots before/after are exactly equal: COMPLETED/1/26,
P0 unchanged, P1 stopped, 15 installed slots unchanged, seven O3 slots absent.
This does not install O3 on the accepted host or qualify its operational matrix.
New template/package needs independent review; installation and bounded O3 each
still need separate acceptance/permission. All 13 operational rows stay NOT_RUN.
No push/merge/CI, FINAM request, host Redis/DB0 change or operational O3.
The earlier source-candidate entries below are retained historical records.

2026-10-09 correction: O3 source `6f0a6bf` received **SOURCE HOLD, P1-O301 only**.
The [early-shutdown correction](stage-8/stage8b-p1f-o3-shutdown-correction.md)
passes one existing coordinator/latch across composition → lazy runtime and
rejects retained stop before admission. Fresh retained evidence: 28 exact tests
plus fmt/build/clippy/diff; real SIGTERM/SIGINT barrier cases plus two mutation
controls; ordinary production Market → successor → restart → graceful stop.
This is a focused SOURCE RE-REVIEW CANDIDATE, not independent acceptance.
All O3 operational rows remain NOT_RUN; O2/VPS/P0 unchanged. No installation,
push/merge, CI, DB0 or FINAM access. After source acceptance: one exact artifact/
installation package, permitted stopped update and separately permitted O3.
Earlier entries below retain history.

2026-10-09: [O3 source review candidate](stage-8/stage8b-p1f-o3-source-handoff.md)
contains a fixed composition, production constrained signer and separate DB15
initializer. Local Linux production-process run7 passed one paper Market,
post-truth successor M10, SIGKILL/restart without duplicated effects and bounded
graceful stop. Components: 23 exact tests plus fmt/build/clippy/diff PASS.
Minimal disabled service templates and retained source/ELF identities accompany
the immutable source package. The witness used a disposable synthetic root;
it is NOT VPS/O3 operational acceptance or a qualified release installation.
Accepted O2 remains COMPLETED/1/26; root/history/P0 unchanged.
All 13 operational O3 matrix rows remain NOT_RUN. Next: source review, narrow
artifact/authority closure, stopped installation and separately authorized O3;
then O4 WS/reconnect/freshness/EOD and multi-session ALOR comparison.
No VPS, DB0, FINAM request, push/merge or CI run was performed for this package.
Earlier dated entries are historical.

2026-10-08, after 20:14 MSK: **O2 OPERATIONAL ACCEPT / CLOSED** in the
[independent review](stage-8/reviews/REVIEW_2d67937_O2_BOUNDED_20261008_2004_RU.txt).
Accepted installation `2d67937`, compiled source `09dfecb`; one bounded attempt
completed at **COMPLETED/1/26**. Existing root is adopted (marker generation 5,
seal generation 1), Replay callback count 1, requests 0, Stage6 journal frames 0.
Post-deadline evidence records P1 stopped, P0 unchanged and DB15 empty; it is a
dated observation, not a fresh operational permit. No O2 repeat/rebootstrap.
The [O3 preparation package](stage-8/stage8b-p1f-o3-preparation.md) maps existing
production APIs and local witnesses to the next bounded synthetic/restart slice.
It explicitly records the missing executable composition for the current
observed-M10 profile; it is NOT a runnable or accepted operational O3 artifact.
No remote mutation, signing, service start, push/merge or GitHub CI is included.
Stage 8B-P1-f remains open: O3 → O4/WS/EOD/ALOR parity → aggregate acceptance.
Earlier dated entries below are retained history, not the current O2 verdict.

2026-10-08: first-boot Replay correction `09dfecb` is independently
**SOURCE ACCEPT + ARTIFACT ACCEPT**. The
[non-activating installation successor](stage-8/stage8b-p1f-o2-replay-installation.md)
reuses the accepted three ELF bytes without a rebuild. Fresh read-only VPS
preflight confirms **FAILED/1/23**, P1 stopped, P0 unchanged and matching old
installation. Five replacement slots are prepared locally; terminal history,
receipts, retained inputs, units and calendar are preserved. Installation
review/permission and a separately authorized fresh bounded O2 are still ahead.
**NOT INSTALLED; O2 HOLD.** No phase signing, timer, service action, remote
write, push/merge or GitHub CI is included. Earlier entries below are historical.

2026-10-08, after the 15:15 MSK attempt: the accepted credential installation
reached `ReadyForBootstrap`, then stopped at bootstrap exit 66. Current terminal
frontier is **FAILED/1/23**, P1 stopped, P0 unchanged; no durable root or DB15
entries were created. Offline replay of the exact retained source/config found
a BO Sell intent from the ordinary paper Replay callback, incompatible with
the first-boot zero-intent contract. The
[narrow first-boot observation correction](stage-8/stage8b-o2-first-boot-replay-correction.md)
is a source review candidate. No new run, timer, installation or remote change
is included. O2 HOLD; source acceptance/build/installation must precede a
separately authorized fresh phase. Prior entries below are historical.

2026-10-08: lifecycle-credential correction `817985c` is independently
**SOURCE ACCEPT + BUILD ACCEPT** in the
[retained review](stage-8/reviews/REVIEW_817985c_O2_CREDENTIAL_SOURCE_BUILD_20261008_RU.txt).
The [credential installation successor](stage-8/stage8b-p1f-o2-credential-installation.md)
reuses those three exact Linux ELF files; no rebuild, production Rust/Cargo,
unit, strategy or permission changes. Fresh read-only snapshot confirms
**FAILED/1/19**, the unchanged installed manifest, P1 stopped and P0 running.
This is an installation **review candidate**, not an installation or O2 run.
Five replacement slots: three ELFs and two installation manifests. History,
archives, generated FAILED19 inputs and current calendar stay unchanged.
Next: package review → separately authorized non-activating update/postflight
→ separately authorized fresh-phase preparation and one bounded O2.
The old failed phase/source/key must not be reused. O2 remains HOLD; continuous
paper, WS/freshness/EOD/O3/O4 parity and live micro remain later steps.
Earlier entries below describe history, not the current terminal frontier.

2026-10-07 terminal recovery is independently **OPERATIONAL EVIDENCE ACCEPTED**
in the [retained review](stage-8/reviews/REVIEW_21cc7eb_TERMINAL_RECOVERY_EVIDENCE_20261007_RU.txt).
One accepted `21cc7eb` operator call closed the old incident at **EXPIRED/1/12**;
P0 and installed `e05b4bf` stayed unchanged, P1 stopped. Fresh read-only inventory
at 17:36 UTC confirms the complete accepted control tree, including both archived
materialization files and original source mode 0400. O2 is still HOLD.
The [full successor installation package](stage-8/stage8b-p1f-o2-terminal-successor-installation.md)
reuses all three qualified `21cc7eb` ELF bytes without a rebuild. It is a local
review candidate only: no installation, phase signing, service action or timer.
The October-8 calendar is proposed, not an authorized or scheduled attempt.
Next: package review/current CI → separately permitted stopped installation
and evidence → separately permitted bounded O2. Existing O3/O4 WS/freshness/EOD
and multi-session ALOR parity remain ahead. Earlier entries retain history only.

2026-10-07: installed `e05b4bf` reached materializer exit 0, but O2 stopped
before bootstrap at external-file custody (create 0440 masked to 0400). Cleanup
refused pending materialization; observed head **ACTIVE/1/11**, pending sequence
12, deadline elapsed. P1 stopped, P0/installation preserved, credentials absent.
The [external-mode source correction](stage-8/stage8b-p1f-o2-external-mode-correction.md)
adds explicit descriptor permissions for new files and regression witnesses.
Prevention source `d866cf992a963fbd76c4532aae14088f6e6046ee` and its exact
terminal-only implementation contract are independently accepted. The
[terminal-only implementation](stage-8/stage8b-p1f-o2-materialization-abort.md)
is independently SOURCE ACCEPTED at `3bfd98a`. It archives original pending
and source bytes, commits only EXPIRED/1/12, and guards restart/response loss.
This result is tested locally, NOT executed on the VPS. The
[authority/full Linux artifact preparation](stage-8/stage8b-p1f-o2-abort-artifact.md)
rebinds accepted source without Rust/Cargo changes and qualifies the three ELFs
offline. Artifact review, fresh CI and explicit operational authorization remain
required. Do not replace the old installation before terminal recovery.
O2 HOLD, O3/O4 still ahead.
Earlier dated entries are historical, not the current operational head.

2026-10-06 acceptance / successor preparation: `f0e880d` is independently
SOURCE / PACKAGING CORRECTION ACCEPTED; October-6 failure/cleanup evidence is
also accepted. Fresh read-only inventory confirms actual FAILED/1/10. The
[canonical-template installation successor](stage-8/stage8b-p1f-o2-template-encoding-installation.md)
reuses all three accepted ELF bytes, binds four changed slots and an October-7
candidate calendar, preserving complete history, diagnostic input, both exhausted
timers and prior transactions. Package review candidate only; no installation,
phase, timer or retry performed. O2 HOLD; O3/O4 still ahead. Earlier notes below
describe the preceding local correction candidate.

2026-10-06: bounded O2 reached materializer exit 0, then guardian rejected the
packaged supervisor template (final LF violates exact canonical JSON). Cleanup
retained **FAILED/1/10**; P1 stopped, P0 and installed payload unchanged.
The [narrow packaging correction](stage-8/stage8b-p1f-o2-template-encoding-correction.md)
passes actual-package regressions and accepted-release offline materialization
through ReadyForBootstrap, exact reread and idempotent replay. Fixture-only
authority and historical clock; no operational bootstrap or retry. O2 HOLD.
Next: correction review, successor package bound to FAILED/1/10 and a fresh
calendar, separately authorized stopped installation and bounded O2. Existing
WS/O3/O4 work remains separate. Earlier dated status below is historical.

2026-10-05 artifact acceptance / installation preparation:
`1062691` is independently ARTIFACT / GOVERNANCE ACCEPTED in the
[retained review](stage-8/reviews/REVIEW_1062691_O2_V4_TIMESTAMP_ARTIFACT_RU.txt).
The [V4 timestamp installation successor](stage-8/stage8b-p1f-o2-v4-timestamp-installation.md)
is a non-activating package review candidate. All three accepted ELF bytes are
reused, with October-6 candidate calendar and exact old/new inventory.
Read-only VPS inventory at 15:48 UTC confirms FAILED/1/8 and the old installed
manifest; no remote mutation, Redis/FINAM request, signing or run occurred.
The exhausted October-5 timer/one-use marker and old transaction are preserved;
only their exact terminal form is admitted by the new installation preflight.
O2 HOLD. Next: installation review/current CI, separately allowed stopped apply,
then separately allowed bounded O2. O3/O4 operational parity stays open.
The earlier artifact-candidate note below is historical.

2026-10-05 source acceptance / artifact follow-up: the [independent review](stage-8/reviews/REVIEW_f3b3499_O2_V4_TIMESTAMP_RU.txt)
accepts `f3b349949802abd5eff80cad6b9e9fc37bc327e1` as SOURCE / AUTHORITY ACCEPT.
The [full V4 timestamp successor artifact](stage-8/stage8b-p1f-o2-v4-timestamp-artifact.md)
is a binary review candidate, not installable or operationally accepted.
All three ELFs are built from that exact accepted tree; packaging adds no
production Rust/Cargo/workflow changes. Fractional production assembly/staged-consumer
qualification and existing Linux release guardian/recovery tests are required.
O2 remains HOLD; the October 5 failure's exact cause remains unproven. Preserve
the actual terminal history (last recorded FAILED/1/8) through the later,
separately permitted installation. No new run, timer, live writes or VPS access.
Next review is the artifact package; O3/O4 WS/freshness/EOD parity remains open.
The earlier dated source-candidate note below is historical.

2026-10-05: the authorized one-shot O2 stopped at materializer V4 self-validation
after five GETs, before bootstrap. Retained terminal frontier: FAILED/1/8;
the earlier history is preserved. O2 remains HOLD. A timestamp precision defect
is reproduced and corrected locally, but is not proven to be the exact cause of
that attempt because its rejected bundle was not retained. The
[narrow source-review candidate](stage-8/stage8b-p1f-o2-v4-timestamp-correction-2026-10-05.md)
preserves V4 receipt/capture chronology without a clock tolerance. Candidate
authority rebinding is an inventory-only follow-up, not independent acceptance.
The immutable package is built from a clean checkout; separate local WS and
scheduler changes are excluded. No VPS, installation or retry in this slice.
After source/authority acceptance: rebuild the full consistent artifact, install
under its own gate retaining FAILED/1/8, then separately authorize bounded O2.
The dated notes below are historical and superseded where applicable.

2026-10-04: sparse artifact `823fd35` independently ARTIFACT / GOVERNANCE ACCEPTED;
exact-head CI run 37139561774 completed `rust` + `redis-smoke` successfully.
PR #12 merged at `2bc3e49b2951e9bd977e7e6627df0361f5e57a75` (same reviewed tree).
The [sparse installation successor](stage-8/stage8b-p1f-o2-sparse-installation.md)
is a non-activating package review candidate, retaining FAILED/1/6 and receipts
2/4/6. Eight replacement slots, unchanged accepted ELF bytes, policy V3,
bootstrap schema 2, emitted source V4; candidate calendar 2026-10-05.
Local evidence accompanies the immutable package; it is not installation or
operational acceptance. O2 HOLD. No VPS/Redis/FINAM access, signing, installation,
root migration or phase activation in this slice. WS/freshness/EOD remain O3/O4.
The dated notes below are historical and superseded where applicable.

2026-10-03 acceptance update (supersedes the local-progress notes below):
`d63c378a51899a4d407dddc732896e89ccc51b43` is independently **SOURCE ACCEPTED**
in the bounded sparse-M10 source boundary. The immutable source ZIP exists and
its SHA-256 is `30b1dccaf53f3e82fe29b062c83dec13c2605e9de212a47609499a9c4e16ff0d`.
See [review](stage-8/reviews/REVIEW_d63c378_SPARSE_M10_RU.txt) and
[authority/artifact follow-up](stage-8/stage8b-p1f-sparse-m10-authority-closure.md).
Authority inventories were refreshed at `4668b42` without changing accepted
Rust/Cargo, legacy policies or CI: local checker and 45/45 negatives PASS.
The [sparse-selected artifact](stage-8/stage8b-p1f-o2-sparse-artifact.md) has a
completed Linux/amd64 offline release build and release-library/exact-ELF
qualification. Final postseal gate results accompany the immutable package;
fresh GitHub CI and independent artifact/closure acceptance remain separate.
O2 HOLD; no installation or execution authorized.
The following dated progress notes describe the pre-review source work, not
the current acceptance verdict.

2026-10-02 local update: the [sparse-M10 correction](stage-8/stage8b-p1f-sparse-m10-correction-progress.md)
is in progress on `stage8b-sparse-m10-correction`, not source-accepted or deployed.
Local rolling-receipt retention, a synthetic V4/paper ACK/truth/XACK/restart
witness, and explicit sparse selection in the fixed materializer are implemented.
Protected materialization policy V3 selects source V4 and retained raw snapshot
cross-validation; old policy V1/V2 paths remain strict. No deployed policy changed.
The fixed process now passes its sealed initial source context through verify-only
S05. Exact-ID recovery can resolve an older retained receipt before reclaim;
synthetic ACK/truth restart tests reject missing/corrupt/swapped receipts without
repeating effects. Fresh-source discovery from Redis hashes remains forbidden.
The fixed operator now consumes staged V2 under explicit protected sparse policy;
guardian selects the bootstrap-bound V4 parser and retains its transactional
write/recovery path. Legacy staged V1 remains strict. Raw FINAM admission stays
inside the fixed materializer, not the durable runtime. Real-History staged
admission and synthetic guardian interruption/replay are locally tested. The
existing cross-crate linked witness now also passes with 404 real History M10
(18 sparse), explicit synthetic current-session controls, fixed producers, one
paper command, durable truth, XACK and clean readmission. Producer restart reads
both receipts from disk; post-truth readmission discards the rolling pair and
resolves the old receipt from sealed exact-M10 evidence. Four changed/lost/added
overlap controls reject before state or Redis advancement. This is a bounded
library witness, not an installed fixed-process or SIGKILL run. Journal-ahead recovery now
binds the Redis source tuple to protected RequestAccepted evidence and authenticated
S0 before retained-receipt lookup/XAUTOCLAIM; callback/S1 remain post-permit.
Local tests reject missing/corrupt receipts, rehashed alternate source, copied
hashes and changed tuples without PEL-owner/delivery, journal or seal mutation.
The preset shutdown latch prevents callback/S1; successful replay does not append
a second RequestAccepted. This is clean recovery evidence, not a SIGKILL run.
2026-10-03: an explicit bounded Published-pair handoff now reaches verified S05
before owner acquisition. The producer requires both Published states, adjacent
sequence and valid phase lineage. S05 checks initial-source overlap and rereads
both exact Redis entries before installing either; failure leaves no partial
admission. Only these two new canonical payloads are admitted, with no initial
bucket rebinding or disk/hash discovery. The real-History linked witness uses
this S05 path before Market processing and schedule-committed restart. Sealed
recovery remains separate and still requires retained evidence. This is an
in-process source interface, not an operational polling/WS or fixed-CLI input;
the installed daemon has not gained automatic rolling-source admission.
The typed `execute_stage8b_p1e_observed_run_v1` now shares normal fixed config,
credential/seal validation, signal supervision and owner startup. Its pre-S06
helper performs S05 and exact two-entry admission under the shutdown latch.
The linked witness executes that helper. Missing/changed sources reject;
preset and in-flight stops return no session, claim, callback or XACK. A caller
must supply the independently admitted Published pair; there is no new CLI,
filesystem search, operational source registry or automatic polling channel.
The `published-window` scope contains prior results; the `full` source gate
is required for review of the current tree, with pinned authority drift reported
separately (no authority pins refreshed).
Local gate logs and exact source inventory
are under `reports/stage8b-sparse-m10-local/`; no immutable final ZIP yet.
O2 remains HOLD. [WS / operational parity tracking](stage-8/stage8b-operational-market-data-parity-checklist.md)
is explicitly retained for existing O4 and later paper-session gates; local
historical replay does not close these checks. No VPS/P0/DB0/terminal-history
change or new phase execution is authorized by this status update.

This document is the operator/developer status source of truth. It intentionally
separates what already exists from what is still forbidden for continuous
runtime-live.

The stable macro-roadmap is fixed in [roadmap.md](roadmap.md). Review may split
an accepted macro-stage into smaller patch gates, but it does not renumber or
replace the Stage 0–13 roadmap without a separate roadmap ADR.

## Active Stage 8B-P1-f source boundary

Current development direction (project owner, 2026-09-30): current ALOR systems
do not use riskgate. The [no-riskgate / short-warmup ADR](adr/adr-stage8b-bo-only-no-riskgate-short-warmup.md)
and [handoff reconciliation](stage-8/stage8b-p1f-bo-only-handoff-alignment-2026-09-30.md)
fix the narrow source correction: baseline07 BO-only paper without mandatory
High180/lb120 reconstruction, using model-required recent history. The
[additive source implementation](stage-8/stage8b-p1f-no-riskgate-source-correction.md)
is independently **SOURCE ACCEPTED** at `2f46491a4f63249f64676306d5f9c3445818f4f9`: explicit profile
V2 / wire V3, four prior sessions plus current prefix, disabled accounting and
profile-bound restart. Legacy V1/V2 validation is retained.
The installed profile still requires 121 history / 120 riskgate sessions and
the minimum 180-day query. Historical acceptance below does not make that
dependency a requirement of the new target. No VPS change or activation authority
is introduced. The [narrow authority closure](stage-8/stage8b-p1f-no-riskgate-governance-closure.md)
follows the separately recorded build-only correction `7c80d70`: the V1 type
import is restricted to `cfg(test)` so canonical all-features Clippy can pass.
No runtime behavior, Cargo, workflows, checkers or deployed bytes change.
The closure itself changes only authority inventories and status documents.
Build fix `7c80d70` is independently accepted; the `3992fc7` authority delta is
correct. Its test-harness HOLD is now lifted on correction commit
`ca16bf5ab8debe875925421f0d0ee4de0f769525`: **SOURCE / TEST-HARNESS ACCEPT;
P1-NRG01 CLOSED**. The original interrupted `3992fc7` run remains failed evidence.
The [test-only cleanup correction](stage-8/stage8b-p1f-nrg01-harness-correction.md)
has accepted exact-tree qualification: complete durable all-features 388 passed,
default process 42 passed, exact witness 3/3, authority negatives 45/45, fmt and
canonical Clippy PASS; production semantics are unchanged. Fresh required GitHub
`rust` and `redis-smoke` passed before the history-preserving merge of this
completed block (see the October 1 update below). Exact artifact replacement, installation and O2 execution remain
separate gates. The retained
2148 tests and 38/38 frozen model rounds are source evidence, not FINAM live fills.

2026-10-01 update: PR #11 head `c8fe58b` passed required `rust` and `redis-smoke`
in run `36765599251`, but merge was blocked by a new P2 calendar/fetch-range
finding. The owner authorized the [narrow range correction](stage-8/stage8b-p1f-short-history-range-correction.md)
in the same PR: calendar age remains 14 days / four prior sessions; policy and
collector share a positive <=15-day transport envelope for intraday coverage.
The correction `8e7a6472e8b90ccd98d8dca134f09e7fd77c6bdb` is independently
**SOURCE ACCEPTED** in `FINAM_8e7a647_CALENDAR_RANGE_REVIEW_2026-10-01.md`
(SHA-256 `a4f025e8b084f494e2b85c243d79ca765fcaa98d044332d647972dd97f651d25`).
Fresh CI run `36869369875` passed both required jobs and the corrected discussion
was resolved normally. PR #11 merged as `ca1e5da7ea41eec219bce1cfe2bdf4b8d63d9029`;
its tree equals the accepted source. Local and origin main were synchronized.
The [offline no-riskgate artifact preparation](stage-8/stage8b-p1f-o2-no-riskgate-artifact-preparation.md)
uses that exact build ref. It does not install files, issue operational inputs,
activate a phase or reopen source semantics. Prior acceptance remains intact.

The no-riskgate binary artifact at `64f1fd5d00993c01a3109a2f89c990466ac2f781`
is independently **BINARY ARTIFACT ACCEPTED** (review SHA-256
`3366ed7127ca0404d6f96614868c149d132552c999a976859fe2df7d640d8477`).
The owner authorized local preparation of the [non-activating installation
package](stage-8/stage8b-p1f-o2-no-riskgate-installation.md): eight exact payload
replacements, expected FAILED/1/4, retained genesis installation ID and all
terminal history. Calendar candidate is 2026-10-02, four prior sessions from
2026-09-28 through 2026-10-01; it is not an execution appointment. The package
requires independent review and separate installation/phase/O2 permissions.
No VPS inspection, installation or fresh operational PASS is claimed.

The [narrow O2 recovery source correction](stage-8/stage8b-p1f-o2-recovery-source-correction.md)
is independently SOURCE ACCEPTED at `5b8f878833dbf71fa7614152a4a5fb03cbf40b65`.
Both retained account-alias replay and active-manifest selector replacement
findings are closed. The [authority successor](stage-8/stage8b-p1f-o2-recovery-authority-closure.md)
binds these accepted bytes without Rust/Cargo, workflow or deployment changes.
Fresh required PR #9 checks (`rust` and `redis-smoke`) passed in run `36460100665`.
History-preserving merge `9d9bd1192467532d0ee48350d3c531d9e156dee3` is now on
`main`; its tree equals the accepted PR head. The corrected O2 artifact
`7196aaac7c0bf45a03d90742d8ef483078649de6` is independently ARTIFACT ACCEPTED,
including baseline07 and the required replacement of the O1 bootstrap supervisor.
The corrected installation at `60bc482` and its operational evidence are
independently accepted. One separately authorized bounded O2 attempt then failed
in the materializer (exit 70); bootstrap/ordinary P1 did not run. Failure evidence
is independently accepted, **O2 remains HOLD**. At the retained observation after
deadline, authority generation 1 was still ACTIVE at sequence 1, not Expired.
P0 was unchanged and DB15 empty. These are retained observations, not a fresh
VPS inspection.

The [bounded-failure source correction](stage-8/stage8b-p1f-o2-bounded-failure-correction.md)
is independently SOURCE ACCEPTED at `590304af44830197704503c8ebc67329693ac75b`.
P1-O2REC01 and P2-O2DIAG01 are closed. The recovery artifact at `43d5f4e`
was accepted, its required CI passed, and PR #10 merged as
`589b80144adaa4c615aaa94781035d5a6af64c71`. The separately authorized old-phase
terminal recovery is independently **OPERATIONAL TERMINAL RECOVERY EVIDENCE
ACCEPTED**: one cleanup exit 0, `EXPIRED`, generation 1 / sequence 2 at
`2026-09-30T06:07:41Z`, exact returned/durable receipt and history validation.
P0, installed bytes and selector were unchanged; P1 stopped. These are retained
observations, not a new live snapshot. The old `BarsTruth` cause remains unknown;
**O2 itself is not passed**.

The [full successor artifact and terminal-preserving update](stage-8/stage8b-p1f-o2-terminal-successor.md)
at `3923c5c94f27a1dc980297f289c10ecca652f99b` and its non-activating installation
evidence are independently accepted. Three binaries were built from exact merge
`589b801`, retaining the genesis-bound installation ID and prior terminal history.

A subsequent separately authorized bounded O2 on 2026-09-30 failed before
bootstrap: materializer exit 70, `history_missing_m1` at
`2026-04-10T13:27:00Z`. One cleanup exit 0 recorded **FAILED, generation 1 /
sequence 4** at `09:36:38Z`; the earlier Expired/2 history is retained. P0 and
installed bytes were unchanged, P1 was not bootstrapped and DB15 remained empty.
These are retained observations, not a fresh VPS inspection. Evidence ZIP
`finam-o2-3923c5c-bounded-successor-evidence-20260930.zip`, SHA-256
`527d20dbc23079d9151f6868c81cab135b2db5c53fac2dce24fce64a83cac2d7`, is prepared;
independent acceptance of this attempt is pending. **O2 remains HOLD.**

Next: review the exact no-riskgate installation package, then separate operational
gates with fresh preflight and calendar/freshness checks. Do not retry the old long-history contract or loosen required recent-bar
quality checks. No new recovery framework is required.

### Earlier accepted milestones (historical boundaries)

The O1 immutable package at
`8864a2bbba64ef930073fae4e71dfcde82ceba58` and its operational-evidence
correction at `997e8a1d201048fcdec0e948660f32a0bee3cceb` are independently
accepted. O1 non-activating provisioning is closed. The accepted observation
proves `EXACT_INSTALLED`, exact managed bytes/custody, unchanged active P0 unit
identities, empty DB15, absent operator material, uninitialized durable state
and no P1 activation. P1-O1E01/P1-O1E02 are closed. The installer did not
contact Redis or FINAM and did not reload, enable or start systemd. Preparation
of one separate O2 fresh-materialization/bootstrap package is authorized; O2
execution and all provider/live surfaces remain closed pending independent
acceptance of that package.

The O2 R0 contract at `b8d573ab940e7a9ae5162e2da63faad4f6e38dab`
was superseded by the independently accepted O2 R1 execution contract at
`a9f8fe30a45752c943f9e399775322d83fcd8a36`; `P1-O2C01` and `P1-O2C02` are
closed at contract level. The accepted R1 contract defines unit-level systemd
runner supervision with exact
`Completed`/`Failed`/`Expired` deadline semantics and an exact-account FINAM
GET method/route allowlist that includes the complete orders snapshot but no
order execution. It also fixes public-key ordering, the empty control-root
skeleton and the fifth read-only evidence facade. It performs no key
generation, target/FINAM/Redis contact, daemon reload or service start. One
immutable execution artifact may now be prepared. Its review and actual O2
execution remain separate gates.

The ALOR-freeze source correction at
`aacd81c3a9181f9d0aa55d891f76cb573b453b8d` is independently `SOURCE
ACCEPTED`; its tree is `68efe82a75c242d2d5c82f304dbe8b5d74fb0330`, reviewed archive
SHA-256 is `8dc7fa6d4091eb1ef75a76d7d7178fa3295687204b2110f2459bff644a3f0f5c`,
and acceptance-review SHA-256 is
`7b0dcf7131660881f711a2ec97bfdccee399f75c9ab50e8e009b52ba73c30a75`.
PAR02, O2A01 and O2A02 are closed in source. The accepted target is the
`imoexf-baseline07-bo-only-paper-v1` profile: first-boot History, High180 and
Replay use candle-start model labels while canonical bar identity, hashes,
watermarks and Redis identity remain close-bound. The O2 custody source uses
the service group and exact post-umask mode, and stopped-proof polling is
monotonic-bounded. `StopNotProven` remains typed API code 72 while the current
operator CLI maps runner failures to process exit 70; O2 artifact evidence must
assert the latter unless typed process propagation is changed and reviewed.

The old O2 artifact at `1090de4` is a superseded infrastructure checkpoint,
not an accepted artifact for the corrected profile. Source acceptance opens
only a fresh O2 identity/binary/template/non-activating package rebuild from
`aacd81c`; it does not authorize use of the old binary, O2 execution,
installation mutation, Redis activation, FINAM writes, broker dispatch,
runtime-live or real orders.

Stage 8B-P1-e I1 aggregate candidate
`a9bcd940635b62c2a13f8d378453e6ca21511e30` is independently
`CLOSED / ACCEPTED` in source, installation/systemd material and retained
evidence scope. Its accepted tree is
`2d4196abf22d95af8e794bd0ae9c360794e44802`; the reviewed handoff SHA-256 is
`5dfb664d86f37c00441c40b0d622db1fc87f6559812ab726d2a076c1f6bac81d`.
This closure preserves the independently accepted process (`1086b8d`),
telemetry (`b6f6d5b`) and fixed-installation (`7f2e876`) boundaries.

The independently accepted P1-f R4 design baseline is
`5d81b8e212300858246237a227a95d115dd67c2d`. P1F-Ia guardian foundation is
independently `CLOSED / ACCEPTED` at
`9be356b04a38e627337ed148ccc9fbdaebae8d4a`; all FI01–FI06 findings are closed.
P1F-Ib correction R2 is independently `CLOSED / SOURCE ACCEPTED` at
`7c481bc60699b514b016e8dffe62eb9ca462a100`; its accepted review SHA-256 is
`098a24fc87871968bc6e7b0a77deefffd403bc56d997d21af18e1869750acf7e`.
P1F-Ic fixed producers and retained high-water are independently accepted at
`5c2656fbe8691da256b5380dd16ce6f6b6aa1fa8`. P1F-Id fixed Redis composition
is independently SOURCE ACCEPTED at
`512db6e6e652a2b0a15be7b6dcb72b96e231950d`; its review SHA-256 is
`3208f8472f7e9a0109f41187458f78bfdab780029b4cc6be610640e5c652b1b9`.
P1F-Ie is independently `CLOSED / SOURCE ACCEPTED` at
`940377ab2bd406be31547200ca0b8cc3bb0f3e22`; its acceptance review SHA-256 is
`94b224e56c30e4ad54b5db6d0d744b1fd7fbf06897e58af9be3382a3c9d5af96`.
P1-IE01 and P2-IE02 are closed, so P1F-Ia through P1F-Ie form the accepted
source baseline. P1F-O0 is independently `CLOSED / READ-ONLY PREFLIGHT
ACCEPTED` at `98148b80dacddf44c58204c1af9403bb6b47f8d3`; its acceptance review
SHA-256 is
`a357514bf2d36ae2a47276da268d87bbd785ee65d00fcb86dcf6f57421061498`.
Its retained observation of `stage8b-p1f-isolated-vps-1` uses
`INFO server` for Redis server version and covers the complete fixed-install
P1 user/group, path, systemd unit/template and recovery-instance inventory in
addition to target identity, resources, empty DB15 and retained P0 identities.
Every P1 systemd query is status-checked before evidence emission; an executed
two-case behavioral control distinguishes successful empty FragmentPath from
empty stdout plus nonzero query status.
O0 has observation authority only. The immutable O1 package binds the accepted
Ie runtime source, accepted fixed installer and its five public payloads. The
first package `f2fe5a2` was held for P2-O101; corrected package `8864a2b` was
accepted and is the exact source of the retained installation. O1 operational
evidence is accepted and authorizes only preparation of a separate O2 package;
it does not authorize O2 execution.
Source authority is not activation authority.
Operational installation or service start, Redis DB15/DB0 activation, VPS
deployment, paper-provider execution, FINAM POST/DELETE/send, broker dispatch,
runtime-live and real orders remain closed until separately reviewed P1-f
implementation and operational gates explicitly authorize them. Historical
candidate descriptions below are retained as lineage and are not the active
project status.

The P1F-Ia correction implements only the accepted
trusted-control-root model without performing installation or activation. It
adds a root-only guardian, signed one-time genesis and activation, retained
hash-chained phase claims, replay-derived head state, crash-resumable
claim/materialization/stopping/terminal transactions, exact O2 source/config
finalization, exact prepared-event and pending-stopping recovery,
process-owned monotonic-bounded deadline permits, no-grace public stopping
resume after loss of the monotonic witness, descriptor-relative restore
exclusion and permanent administrative quarantine. Real Linux
multi-UID evidence proves that the service UID cannot mutate authority;
guardian tests cover concurrent ownership, rollback/tamper, same-Active
continuation and freshness. Coherent hidden full-control rollback remains
explicitly outside local detection and requires separately reviewed rebind.
The accepted design binds
the already-paid isolated VPS as a coexistence target: existing P0 services
remain outside P1 control in DB0 while typed P1 roles are restricted to DB15
and exact paths. It adds a policy-bound source/config/materialized-receipt
identity chain, exact hashes for eight production Lua scripts, ten accepted
source-operation mappings, two explicit conformance traces, six route-specific
schedule frontiers and 45 model cases. Phase receipts and consumed-manifest
history move to a root-owned sibling control root with a hash-chained head;
service-owned runtime state remains unchanged and carries no phase authority.
P1F-Ib adds only one fixed local execution owner around the accepted I1 run
binary. Its correction synchronously registers TERM/INT before admission and
uses a direct first-wins signal-handler witness plus an acknowledged actor
barrier before spawn, starts only an exact
O3/O4 child process group, keeps the original linear permit and monotonic
deadline across bounded child restart, performs actual process-group SIGKILL
at ForceKill, uses Linux parent-death SIGKILL, and returns nonzero after
recovered-witness or supervision failure. Real process tests cover pre-spawn
stop, TERM/INT, restart, restart exhaustion, process-group kill, lost guardian
and signal-task failure. Exact pending-stopping recovery reaches the accepted
Ia resume API, while foreign pending state stays rejected. Cooperative child
exit `0` is the only successful operator stop; I1 exits 70/71/72, recovered
stops and invalid phases remain nonzero. Real OS TERM/INT startup tests use the
production pre-spawn composition, assert zero child starts and no marker, and
retain a no-signal child-start control. It performs no operational action and grants no
operational authority. P1F-Ic fixed producers and retained high-water are
independently accepted at `5c2656fbe8691da256b5380dd16ce6f6b6aa1fa8`.
P1F-Id retains eight closed roles, ten accepted operations, exact
Prepared/publication/reread/Published ordering, a production-composed
five-second two-group resource monitor, execution-point hash-only audit,
audited recovery reclaim, process-level terminal audit retention and linked
real-Redis post-effect adapter-result-loss recovery. P1F-Ie is source-only and
does not activate DB15, VPS services or provider execution. P1F-O0 remains
closed pending separate acceptance after Ie.

## Current accepted boundary

- Stage 8B-P1-d3 is independently CLOSED / ACCEPTED at governance authority
  `7dc7c802feca6e79d3a1a9902c181ad7b6afc506`. Its authenticated bounded
  working book now covers deterministic LIMIT Working/Filled/Expired, later
  fill/Day expiry, exact CANCEL resolution, eight canonical projection shapes
  and source-XACK-last. P1-d4 design R0 at
  `b06c78b46d2a5b7a8209d58f1c327d7cf30ae98f` was held with three P1 and one
  P2 finding. R1 at `3a3f14f595b9672b23d421e7a857117fb2c578d2`
  remained HOLD with three P1 and one P2. R2 at
  `16fe6dc535fdd744be9b814ab517386d83f52eac` closed those findings but
  remained HOLD with two P1 findings: classifier domain and S09 outcome count.
  R3 at `e1ce6d3baec3974d8dfd05c2f3de00110e0605bf` was independently
  accepted and authorized source implementation. The implementation attempt
  exposed two contradictions in the accepted proof-cell registry. R4 at
  `ebede1d804f5eff50d6b4b9455edb08735e1be2c` corrected the S09 durable
  equivalence but was held because its S05 early-XACK design invented a second
  command source. R5 at
  `b377c0275f1ce5f01cfe9b223724bf1542f985e2` retained Option A correctly but
  was held with three P1 design/source mismatches. R6 at
  `cb6e6ddf863f314cc96b5f8ac0a75809e8c6824a` closed its V1 chain, sequence
  timing and post-`S_ack` binding findings, then remained HOLD with two P1 and
  one P2 finding. P1-d4 R7 at
  `1a1ea05775f1d15b86fcc3495ad6863b851e9212` is independently accepted. The
  active source review candidate implements its exact precommitted Redis
  command-entry reservation, package-aware P1-d4-before-P1-d2 routing,
  canonical binding bytes and independent package/seal generation chains. It
  retains seven finite recovery owners, 13 generated-Market cells and 105
  total active real subprocess/SIGKILL proof cells, including duplicate and
  conflict variants. Source commit `250f71a5a36c796281e946eeeb557f04818daab0`
  was held with two proof-strength P1 findings. R1 commit
  `0a30516dc359f8c9a7ba331ee1d2b10d0d4b50fa` closed both findings but was held
  with one remaining evidence-exactness P1. R2 commit
  `3d2e54020f929a517bd275b775ae69c1d2974de5` strengthened typed audit facts
  but was held because the independent checker did not interpret base-cell
  allocation timing, effect order and package state exactly. R3 commit
  `0e21a8e844347efbf48fe6e1b57586cc2b674ad7` closed those facts but remained
  HOLD because its retained checker did not exact-freeze base callback,
  command-publication, XACK and source/group-frontier semantics. R4 at
  `b13e73b85e68ae93d3591daf230e518c24556db1` closed that operational-evidence
  gap but remained HOLD because it replaced the accepted exact eight-field
  CrashMarkerV1 with an unaccepted V2 and its checker did not independently
  reconstruct marker bytes, hashes or PID binding. The active R5 correction
  retains every normative registry field, completes every cell to final state,
  records process/filesystem/Redis/counter/audit evidence, compares two clean
  105-cell semantic digests, and fsyncs then exactly restores the GM08/GM09
  pre-kill sequence pair while proving GM07 has no pair. The collector also
  closed narrow day-expiry and target-first checkpoint recovery gaps without
  opening any new external input. Standalone P1-d2 remains unchanged when the composite
  discriminator is absent. R2 also retains exact authenticated V3 sequence
  allocations, independently derives durable truth facts, observes
  provider/schedule invocations at their call sites, and now freezes an exact
  92-row base oracle for allocation prefixes, ordered effects, package phases,
  absolute generations and truth replacement commits. Canonical per-cell audit
  payloads make all three hashes independently reproducible. R4 adds a second
  92-row operational oracle and a typed/hash-bound Redis source frontier;
  callback/publication/immediate-XACK counts, XACK reply/disposition, source
  disposition and exact stream/group/M10 identity are now checked per cell.
  It restores exact CrashMarkerV1 and records the F16 pre-kill `integer:1` reply
  in a separate create-once/fsync/rename/reread 12-field source-bound witness.
  The checker independently reconstructs canonical marker and witness bytes and
  hashes for both 105-cell runs. Forty-one redigested semantic-evidence
  mutations cover all prior cases plus marker PID/schema/domain/identity/audit,
  normalization scope and F16 witness reply/source/PID/order forgeries.
  P1-d4 is not closed until independent source
  acceptance and a later governance-only authority rebind. Operational Redis
  DB0/VPS activation, P1-e, FINAM dispatch, runtime-live, real orders and
  partial fills remain closed.

- An isolated paper-shadow P0 stand is active on the retained native
  Linux/amd64 VPS at source ref
  `9bdc2719ae30e7e59d6db35e8a48246bb15ddd6f`. Redis is loopback-only with
  protected mode and AOF/everysec enabled. A separate FINAM token passed the
  in-process fail-closed preflight with `readonly=true`, 2 visible accounts and
  68 market-data permissions; its root-owned mode-0600 secret file is not part
  of Git or evidence. The WS and paper runtime services are enabled and active.
  Continuous real final M1 bars produced two complete M10 runtime-state batches;
  the consumer has `pending=0` and `lag=0`. Health is `ReadOnly`, readiness is
  `Reconciliation / OperatorLiveArmMissing`, and every order/cancel/real-runtime
  flag remains false. One fail-closed DLQ row records a non-contiguous source
  bar from pre-stable-generation diagnostics; no incomplete bucket entered
  runtime state. This is unseeded live transport/projection evidence, not ALOR
  parity and not the Stage 7B durable paper order/ACK lifecycle. See the
  [initial deployment evidence](stage-8/stage8b-paper-shadow-vps-deployment-evidence.json),
  [live activation evidence](stage-8/stage8b-paper-shadow-readonly-live-activation-evidence.json)
  and [runbook](stage-8/stage8b-paper-shadow-vps-runbook.md).

- The R0-R2B verifier-workdir repair at `50a2d26774ec71342a5acf281704dff09e5c7f0d`
  is independently accepted. A fresh controlled attempt on 2026-09-02 passed
  archive binding, native host preflight and the pinned Generation-2 ceremony
  verifier (`13 + 1` bindings), then failed closed before run 1 when the
  systemd aggregate trigger reported a dependency-job failure. Uninstall and
  both custody layers passed: no unit, binary, transaction state, private
  material or proof container remains. Generation 2 is inactive and R2B is
  `NOT_ISSUED`. The native installation proof is deferred until a reviewed
  failed-unit diagnostic exists; it does not block isolated FINAM paper-shadow
  parity work. See
  [the evidence summary](stage-8/stage8b-p-r2b-generation2-native-r2b-deferred-systemd-attempt.json),
  [the ADR](adr/adr-stage8b-native-proof-defer-for-paper-shadow.md) and
  [the paper resumption plan](stage-8/stage8b-paper-shadow-resumption-plan.md).

- Stage 8B-P R2B Generation-2 Backup/Restore R0-R1 is independently accepted at
  `3029bab714f8b75daaba3946ed858426515b4165`; its immutable review archive has
  SHA-256 `ee7deefa31dcf6b126408452f4772081ba20999c90ef58cf52df7b873869759f`.
  Stage 8B-P R2B Generation-2 Composition Rebuild R0-R1 Exact Phase-6 Evidence Closure is
  independently accepted at
  `c74382a7e3a63d3673dec220ff4e9caaba6b48ee`; its immutable review archive has
  SHA-256 `2185e1af518bbfadb7e9f426cacab00d444dcdd8ca37957c1e4f9d3901e09a62`.
  Stage 8B-P R2B Generation-2 Composition Rebuild R0 at
  `1a1933f90075591a88d4631c7c72599a1262115d` remains the accepted substantive
  predecessor; production binaries rebuilt in R0-R1: false. Generation 2 remains inactive.
  The accepted typed evidence proves exactly one failed attempt: ordinal `1`,
  `POST /v1/sessions`, `NETWORK_CONNECT_FAILURE`, no HTTP status/body, and all
  dispatch/effect/order flags false. Production binaries were not rebuilt.
  The active candidate is **Stage 8B-P R2B Generation-2 Full Transaction
  Rebind / Native Controlled Installation Proof R0-R2B verifier-workdir repair**. The prior
  review-only R0 package at `2a3ae5cc3f7ecc32962dd69c8af781b51d647bba`
  was not accepted and was never executed. Its static contract
  binds the unchanged six-phase, 31-service, 18-unit graph to six inherited
  Phase-1/2 ELF and six accepted Generation-2 Phase-3/6 ELF. The native runner
  now starts from the actual reviewed ZIP, pins the privileged image ID,
  installs 18/18 exact units, preserves root terminal mode `0400`, verifies
  the temporary ceremony in memory and destroys its tmpfs source. The R0-R1
  review accepted those substantive corrections but denied execution because
  cleanup began after early archive/argument failures and tmpfs was not protected
  by a no-swap precondition. R0-R2 installs the fixed-path cleanup guard before
  the first failure-prone operation, makes cleanup failure fatal, requires zero
  host and container-visible swap entries, and limits host-attestation age to
  15 minutes. The R0-R2 review accepted those closures but reproduced one remaining
  Docker cleanup issue: daemon/query errors could be mistaken for an absent container.
  R0-R2A destroys the host source first, bounds Docker queries/removal, treats unknown
  state as failure and requires VPS destruction when container absence is not proven.
  R0-R2A was independently accepted and invoked once on the dedicated disposable
  VPS. Archive, host, image, ceremony metadata and both no-swap checks passed. The
  container was created with `network none`, but the pinned ceremony verifier failed
  before unit installation with `Error: Input`: Docker's empty image working directory
  started `docker exec` at `/`, while the verifier correctly rejects a ceremony below
  its current working directory. Cleanup passed, the host ceremony and container are
  absent, private material retained is false, and no transaction phase started. R0-R2B
  adds only `docker exec --workdir /work` for the verifier and is independently accepted.
  Its first controlled execution passed archive/host/ceremony verification and
  stopped before run 1 at the systemd transaction graph; the exact failed unit
  was not retained by the accepted cleanup flow. A repeat execution is deferred
  until redacted failed-unit diagnostics are reviewed.
  Failure and stale-replay properties are hash-bound to accepted Implementation R0-R1A;
  the native runner proves the exact success-to-expected-fail-closed path and
  clean reset. Static checks cover 79 contract mutations and 18 attestation
  mutations plus live-swap and Docker-cleanup runtime cases. The full two-run
  native proof has not completed. The developer Docker daemon is ARM. A separate
  clean Ubuntu 24.04 native Linux/amd64 VPS was used for the accepted
  verifier-workdir attempt and is now retained for isolated paper-shadow work
  under an explicit reviewer/operator decision; it contains no Generation-2
  private material or production broker credentials. Generation-2 private
  material remains offline as the accepted encrypted backup; no plaintext
  ceremony is retained in the repository or handoff. Generation 2 remains
  inactive, production credentials are not installed, controlled installation
  is not performed and R2B authorization remains `NOT_ISSUED`. FINAM,
  AuthService external network, broker GET/POST/DELETE, dispatch, Redis live,
  runtime-live and real orders remain closed.
  The active x86_64 VPS has been used only for a native static engineering
  rehearsal in a separate directory: the checker and 40/40 contract mutations
  passed against the public G2 ELF evidence. Because sensitive trading
  cotenants are active, no proof or privileged container was created, no
  ceremony or credential was transferred and this result is explicitly not
  formal native acceptance evidence.

- Stage 8B-P R2B Implementation R0-R1A is independently accepted at
  `6672819e357a3c2a2c1e73e5408c393da01913a1`. Controlled Installation / Full
  Transaction Proof R0 is independently accepted as a design-only boundary at
  `1e4db79288b0809fd5975edfdd0fc14740bcc8c6`; its immutable archive
  `moex-trading-project-1e4db79.zip` has SHA-256
  `5d55ccd8a585d6da780531aa237c9fba215328bce502b1099a8dc5aa3c22faea`.
  Initial Controlled Installation Implementation R0 preflight at `b9f0c43` was
  not accepted because it incorrectly claimed aggregate success under no
  network, mixed a fresh canary domain with production authority, omitted the
  graph trigger and had an incomplete uninstall inventory. The current
  R1 at `9fd9fa9` closed those findings but was not accepted because its
  production oracle could accept an auth/client failure before any request.
  The current candidate is **Implementation R0 Preflight R1A**. It additionally
  requires exact typed evidence for failed attempt #1, `POST /v1/sessions`,
  with only request-level network failure or timeout and every effect flag
  closed. It retains the proof-only aggregate trigger, all 19 unit removals,
  all 12 binary removals, final systemd image and fresh-handoff source mount.
  The preflight has not
  created a container, installed a unit, materialized a key or executed the
  proof. R2B remains
  `NOT_ISSUED`; FINAM network, AuthService and broker GET, POST/DELETE, broker
  dispatch, Redis live, runtime-live and real orders remain closed.

- Stage 8B-P R2A8-R1 is independently accepted at
  `5b2079d7d524d2fa6f084f44f961c4b5958c042a`; its immutable handoff is
  `moex-trading-project-5b2079d.zip`, SHA-256
  `903df69b800477706f4b2e95097fe84174f42e89b0a85a4b5fa94430619acb6a`.
- The Stage 8B-P R2B proposals through R4 at `293dbad` were not accepted.
  The active candidate is **Stage 8B-P R2B Proposal R4-R2A Acceptance
  Closure**, a design-only
  runtime-isolation, typed-terminal and reachable-creator correction. It keeps
  the owner-mediated creator/stager chain and adds a built creator entrypoint,
  fail-closed Yama plus exclusive UID8301 admission, pre-runtime nondumpability,
  an exact typed terminal protocol, canonical root verdict, one monotonic
  pidfd-backed child deadline, bounded reap and crash-durable chmod metadata.
  R4-R2 adds the missing no-argument production publisher ahead of the creator
  and retains R4-R1's removal of the creator's cyclic dependency: an
  independently owner-signed upstream authority drives empty-root generation
  1, while an optional predecessor binds only N-to-N+1 continuity.
  Independent review withdrew the previously alleged production dependency
  cycle: the accepted R2A8-R1 current source is external input C0 and the R2B
  writer creates later output C1. The narrow R4-R2A closure freezes this
  distinction, corrects controlled-fixture wording, adds the missing exact
  writer oneshot unit and exact R4-R2 evidence naming. Independent review
  accepted the closure at `f24f1044ac0b29c2f588853b817e519cfe8d3d8b`
  after the deployment-only systemd syntax microfix. The exact
  publisher/creator/stager/writer units place
  `RefuseManualStart=yes` under `[Unit]`, omit unsupported
  `ConditionPathIsRegular=`, and are covered by a section-aware checker plus a
  target-version parser gate. R4-R2A is formally closed.
  Issuance Package R0 at `928168ed47e5b9dd873cd73815fbccecde7a8981`
  retained the correct design direction but was not accepted: its refresh used
  the seven-document effect inventory rather than the six-document read/auth
  snapshot embedded by the R2B helper, and its 30-service graph had no
  production producer for the package issuer's unsigned draft. The narrow
  **Stage 8B-P R2B Issuance Package R0-R1A1 Strict Schema Freeze** was
  independently accepted at
  `ebec9a100c92872134f3de91644cec50e2ed073a`. It binds Auth,
  TokenDetails, GetAccount, Trades, GetOrders and
  GetOrder to embedded snapshot SHA-256 `7c8e6bcd...03c5`, records a fresh 6/6
  public-doc match, and selects a separate no-signing-key draft builder. The
  fail-closed graph contains 31 service invocations in six exact phase targets
  with failure, skip, partial-fanout, mixed-nonce and stale-output propagation
  frozen. R0-R1A freezes seven ordered builder inputs, eleven source-specific
  producer/issuer/UID/receipt mappings, all six complete phase objects, the
  sole signer identity and read-refresh provenance. R0-R1A1 additionally
  enforces exact dictionary
  keysets, the unique ordered six-document refresh inventory and byte-pinned
  acceptance rows. Its 66 acceptance rows and 66 targeted negatives comprise
  the retained 25/25 and 29/29 matrices plus 12/12 strict-schema mutations.
  R0-R1A1 is the accepted design predecessor.
  The active candidate is **Stage 8B-P R2B Implementation Package R0**. It
  materializes the no-argument production draft builder, independent package
  signer revalidation, six phase targets and aggregate target as source only.
  The graph is statically frozen at 31 service invocations; every barrier uses
  exact `Requires=` plus `After=`, targets stop when unneeded, oneshots retain
  no active success state, and unsigned/signed package creation is no-replace.
  The implementation checker passes 52 acceptance rows and rejects 70/70
  targeted mutations. Isolated Ubuntu 24.04 systemd 255 verification passes
  all 18 units without loading or starting them. Implementation R0 requires
  independent review before any activation work. The units are not installed,
  enabled or started. R2B authorization remains `NOT_ISSUED`; operator
  selection, run nonce, credentials and unsigned/signed run packages are
  absent.
- FINAM network access, account-order POST/DELETE, Redis live consumption,
  broker dispatch, runtime-live, strategy-live and real orders remain closed.
  Proposal R4-R2 does not authorize a credential read or any broker request.

- Stage 8B-D R1 at `b3358ba2268da3db4eb8352c097495ebb85575d7` retained the
  proposed bounded-effect architecture but was not accepted as a frozen transition
  package. Review found an inherited P0 governance defect: default CI still invoked
  the historical Stage 5 forbidden scanner, which rejects the accepted current tree.
- GOV-CI-1A terminal Stage-5 authority retirement was completed by the explicitly
  authorized history-preserving administrative merge
  `1dea519cbf2affc3d99866fdae66bbddbafefa24`. Canonical `ci.yml` was unchanged in
  that merge; the historical Stage-5 workflow is now manual-only.
- GOV-CI-1B was independently accepted at
  `13f659f368cbb36a2d38c2b0b88efa376f0b690c` and merged to `main` by
  `7bc9fdab190e011111b15ebdf2f35ff2263a8e34`. GOV-CI-1 is closed.
- Stage 8B-D R2 was independently accepted at
  `f296d0be782b8aa550a20e27600ba16826214349` and merged tree-identically to
  `main` by `50ed5382fdbe2d62ed253d65a312f951e2a267ff`.
- Stage 8B-S R1 at `a675a772e02fa6da1a33973127542696019eb2f7`
  retained the architecture but was not frozen. R2 at `831eec8` closed the R1
  findings but was not frozen because IT followed exact P authorization.
  Corrective Stage 8B-S R3 was independently accepted at
  `afecc2584593570b62cbe7f00ee81f64d4b9b26b` and merged tree-identically by
  `d1581962666aa82b993854d0642e67bd66624032`. Stage 8B-I at `a52fbca` remained
  fail-closed but was not accepted: builder/permit ordering, durable K2 binding,
  exact five-state closure recovery, build/endpoint provenance, arm binding and
  full regression evidence required correction. I-R2 at `21426ee` closed those
  findings but was not accepted because K1 depended on future K2 evidence, K3
  preceded exact attempt durability, and capability/durable cross-binding was
  incomplete. Stage 8B-I R3 was independently accepted and merged exactly at
  `0af222f252cdc2b4c763c9e04935a5cb5f0c6d65`. Stage 8B-IT candidate
  `e44053917a928aeb4bc8e3330a58a693edc31fd3` and corrective R2 at
  `74d07c842f0ef3a02c4c30a919542a108304b52e` were rejected. Corrective IT R3
  was independently accepted and history-preserving fast-forwarded to `main`
  at `14e01a9f838080e196ece5945a7796f2bd2600bc`: reqwest protocol retries
  are explicitly disabled; K4 mints an opaque proof consumed by the Stage 8A-2
  extraction seam itself; request parts live in a sibling capsule whose fields
  the nested adapter cannot forge; raw observations still cannot escape the
  mandatory Stage 8A-3 classifier. The active candidate is now the separate
  Stage 8B-IT-TLS R1 controlled rustls qualification: test-only local CA,
  exact-host validation, HTTP/2 ALPN, wrong-CA/SAN/validity rejection and
  post-handshake timeout/loss classification through the same adapter.
  Production endpoint authority,
  operator arming, FINAM execution, Redis live consumption, broker dispatch,
  runtime-live, real orders, Stage 8B-P/XE and Stage 12 remain closed. A
  separately accepted controlled TLS qualification remains a blocking Stage
  8B-P precondition.

- Stage 8A-0 is independently accepted and closed at
  `c949d7f83aa87cf990204a5b8ae66e5ca37c9f1d`.
- Stage 8A-1 R3 is independently accepted and closed at
  `1ff04154ba4b7a5ee060a73b853ce89bd7442f44`.
- Its independent acceptance review SHA-256 is
  `ac11ffae08cc11c6e11f031deec9ca4e6d55b76eae6bcc5887f85b0fb913c74c`;
  the accepted immutable handoff is `moex-trading-project-1ff0415.zip`,
  SHA-256 `02a332af7ccf1815a79de0f9a025be9d31094160f7977cd3e34de270497138a0`.
- Stage 8A-2 R1 is independently accepted and closed at
  `16180ac4f8eab761b3b055c1f5515f62cd94bfb9`.
- Stage 8A-3 R2 is independently accepted and closed at
  `012c9bfa51c1d6206fbd9a7e1f06f1fc90fdf30d`.
- Stage 8A-4 Design R2 is independently accepted and closed at
  `cc58c10d22db312cd83640f1c1e7fd86861a4594`.
- Stage 8A-4 Implementation R1 was rejected at
  `245fea18f3f22bd4233eed4f9207445efd0a6d46`; Implementation R2 was rejected
  at `3c445aef6dce3f38a81ee477eaa73e56ffdc0a80`; Implementation R3 was rejected
  at `5a846f9852c7fe58b9a24891c22e9d9dafeefd27`.
- Stage 8A-4 Implementation R4 is independently accepted and closed at
  `4caf07c16ddad021add7cffe6e887165e49e1bf0`; its final review SHA-256 is
  `0f8de37819ccc005bbc609bc21f029f5783ccdd43c0a634b4c09614f507c2a0a`.
- Stage 8A-4 durable-composition Design R1 at
  `80fe35ef67e335540e0984781f63a99af794bfe1` was not accepted; its architecture
  was retained. Durable-composition Design R2 at
  `6ddf54ef9d7f740dc59cd2450e78301be3d068cb` is independently ACCEPTED and CLOSED;
  its final review SHA-256 is
  `160b674d661982b6dbaa6248c2c4acaf883543cb8be99318ef04b0787492f4ba`.
- Stage 8A-4 durable-composition implementation Specification R1 was not accepted
  at `e3d0ac39dcff25439a7e78f51142b852d8347a2f`. Specification R2 is independently
  ACCEPTED and CLOSED at `dd01253596527d6cff1db11cc32ae3c3348c96a0`; its
  accepted review SHA-256 is
  `acb8364ee2100bf64e50522823b1da21093f96c73f93b20b4cdf9e7ac09b58ec`.
- I1 R1 at `0678354185c52aff1d6e194b16f80b0a2c84a1f0` was not accepted. I1 R2 is
  independently ACCEPTED and CLOSED at
  `113d2827ef255e8d2c2597a3acb38fe52dd7e52d`; its review SHA-256 is
  `5ef7d0fcc645874a8d9bce7e2d2bb3004f06b038c81b0bf5496582464cb1b9e7`.
- I2 R1 at `65276199b42b3dac5f7b48346dfe11e61f42e41d` was not accepted. I2 R2
  at `e04edea480b049a569385ea342a8802fedd5a307` closed all four R1 findings but
  was not accepted because exact Stage 6/7 action/payload cross-binding was
  incomplete. I2 R3 is independently ACCEPTED and CLOSED at
  `90f46052cc31cea012437eddb59fb7c3ca5c2320`; its review SHA-256 is
  `196c2b69161081f9034eb9399f41245f11ccd7eca229fadc3f8ec842cd1231f0`.
  It provides one private `RequestAccepted` command authority, exact
  endpoint/attribution/PLACE-shape/CANCEL-target validation and binds the
  accepted-command payload digest into the private outcome.
- I3 R1 at `a490bbe700c51f0e9c6debd2a007cb9b5061c3d8` was not accepted because
  its raw Stage7 batch entry was caller-forgeable, truth/control evidence was
  not exact-writer-bound and post-write I/O uncertainty was not sticky. I3 R2
  at `62e5e0509adb9cceb1d9947b5b3f92120e2f19ea` retained the corrected durable
  mechanics but was not accepted: a doc-hidden raw core append remained public,
  Stage8A1 current-owner authority regressed, runtime depended on FINAM, and
  restart required the lost I2 candidate. I3 R3 at `3aa2670` was also not
  accepted because its public sealer was forgeable and incomplete restart
  became ordinary Ready too early. I3 R4 at `4403068` closed those findings but
  was not accepted because fresh-process recovery retained the old capability
  and issuer. I3 R5 at `0d1b14f` closed that gap but was not accepted because
  recovery issuer construction still required readable current control. I3 R6
  is independently ACCEPTED and CLOSED at
  `593ff255ef7826a22e66c9aff6f7ea47acf47644`; its review SHA-256 is
  `1da167c3e7f1266473133d2d8a1412906a26d7f83b5dc026ce84dc7969090257`.
- I4 Design R1 at `06bb09fa13431d0ae34039f37497d4f37914f022` was not accepted
  with zero P0 and three P1 design ambiguities. Design R2 at
  `d1a050a53d95a3d53874bf0866e3598b948dde68` closed those semantics but was
  not accepted because its all-crate-private declaration made the accepted
  cross-crate handoff impossible. I4 Design R3 is active as a docs/checker-only
  slice. It preserves every R2 semantic rule and changes only the Stage7B
  terminal capability to public-opaque/external-nonconstructible for the
  existing `finam-gateway -> runtime-durable-service` direction. Design R3 is
  independently ACCEPTED and CLOSED at
  `81727aae1f648f17961177fc9541e2483cbf07f2`. I4 Implementation R1 at
  `1da0a65ae0246edd837a7e4c060c702ff4cc097b` was not accepted with zero P0,
  two P1 and one P2: it accepted raw current snapshot DTOs/caller time, omitted
  inherited micro-budget/strategy-instance barriers, exposed settlement-only
  getters and traced only 40/12 implementation checks. R2 at
  `6a7f07cfd5b3ea97e64fa6c12f2d493514e1a804` closed those findings but was not
  accepted because its only I4 facade still required the process-local
  pre-effect Stage8A1 issuer, which cannot be reconstructed for a finalized
  request after restart. I4 Implementation R3 is independently ACCEPTED and
  CLOSED at `4a11688c941ee240e377b384042c4bca837b040f`; its final review
  SHA-256 is
  `0377879b5b10c38ef0740af54e3d2b341d980b21824490664d828e8a6d4e0046`.
  It reconstructs the crate-private I4-only read-only issuer from terminal/root
  authority, resamples opaque current sources in process B and preserves the
  exact historical ACK when current readiness is absent or blocked.
- Stage 8A-5 is independently ACCEPTED and CLOSED at
  `bf58b47fdef8af774a4107455dfcc6204e594283`; its final review SHA-256 is
  `72fa3c350dd34aef2d98230dec5547ba25bd7bc752b5b74eedf046e8502b13fc`.
  The accepted handoff is `moex-trading-project-bf58b47.zip`, SHA-256
  `f3de068809f19e44daae5ccd98cf7c8ce131cb4c756d278e8f9dadd01c7d1a9b`.
  Stage 8A is formally CLOSED. Only a separate Stage 8B design package is now
  authorized. ACK/readiness publication, Redis XADD/XACK and live consumption,
  FINAM POST/DELETE, broker dispatch, retry/resend/re-arm, runtime-live, real
  orders and Stage 8B execution remain CLOSED.
- Stage 8B-D R2 is independently accepted and merged. Stage 8B-S R1 was not
  frozen; R2 at `831eec8` was also not frozen due to phase ordering. Corrective
  Stage 8B-S R3 is accepted and merged. The first Stage 8B-I candidate was not
  accepted; I-R2 was also not accepted. Corrective Stage 8B-I R3 is accepted
  and merged exactly at `0af222f`. The rejected IT candidate `e440539` is
  retained in lineage, together with rejected R2 at `74d07c8`. Corrective IT
  R3 uses K4-proof-bound Stage 8A-2 extraction, sibling-private request parts,
  explicit reqwest never-retry policy and a mandatory in-adapter classifier.
  Independent IT R3 acceptance and controlled TLS qualification
  are required before Stage 8B-P; real requests remain unauthorized.

The reviewer transition package is documented in
[stage8a2-reviewer-transition-handoff.md](stage-8/stage8a2-reviewer-transition-handoff.md).

## Detailed transition history

- Stage 6E-R1 is independently accepted at
  `10e357825a701193d964975bb5769bd0745d4986`; Stage 6 is CLOSED.
- Stage 7A-R2c is independently accepted and Stage 7A is CLOSED at
  `2b6d6e90f2350b77fc1d79aa7381e6d9c6566c64`.
- Stage 7B-a-R1 is independently accepted and CLOSED at
  `a947c24bb413a91c5eb0ad97f4ac0b402bfd0641`.
- Stage 7B-b at `cf65ff6183b3a9be5c4df9e1a1adb2510da42b43` was not accepted
  because pathname re-resolution could detach the held lock inode from the
  journal selected after a durable-root replacement race.
- Stage 7B-b-R1 at `f3298fe23f5ab18bc78c98dfbceb1c53baab19fc`
  closed the filesystem TOCTOU but was held because writable constructors
  could accept a second operational identity after root validation.
- Stage 7B-b-R2 is independently accepted and Stage 7B-b is CLOSED at
  `ff3fa2e8908440863b40b838991d4716b33caad4`. It retains a
  linear directory FD plus exact root `dev/ino`, resolves lock/journal children
  through `openat`, locks an identity-scoped trusted-parent namespace file, anchored root directory and sidecar inode,
  and fails closed on root or lock namespace drift before StorageReady and
  every later journal operation. Real subprocess tests inject root replacement
  between lock and journal open and replace the live lock pathname.
  Every writable constructor recomputes the complete operational-identity
  digest and compares it with the root-bound digest before authorization,
  locking or any journal effect.
- Stage 7B-c-R1 is independently accepted and Stage 7B-c is CLOSED at
  `c57ae8d5f98bbb11df0a81f78262d3916b276d81`. It composes the
  accepted Stage 5G clean-restart seed and Stage 6 file journal into one linear
  recovery owner, commits a canonical HMAC-authenticated recovery seal before
  readiness, and fails closed into an explicit zero-effect RecoveryBlocked
  state for missing, corrupt or cross-binding-invalid authority. Namespace
  validation is required before StorageReady and every later writable or
  authority-sensitive boundary. R1 adds direct file-backed B-034/B-039/B-040/
  B-041 witnesses and a real SIGKILL B-032 pre-rename crash witness.
- Stage 7B-d design at `09a22765ae6ee37b304bfed6492bd103da44360d`
  was not accepted as frozen because settlement authority, ACK-versus-poison
  provenance, Redis stable-key semantics and B-052/B-053 slice ownership were
  underspecified. Stage 7B-d-design-R1 was independently accepted/frozen at
  `00cead2989493b44e0d86ead29b95d57a7fbcbe2`. It resolves those design
  blockers and divides durable Redis
  paper-service composition into: (a) lifecycle/seal-before-settlement,
  (b) atomic idempotent ACK/DLQ plus XACK, and (c) composite readiness,
  supervision and restart PEL reclaim.
- Stage 7B-d-a-R1 is independently accepted and closed at
  `8418cfb63ecee6702bf8a2873592b7cad1e711ee` after the original
  `f71eeb926464f6634d485d5720b25c5e026b40d5` candidate was not accepted. It adds an owner-held,
  Redis-free lifecycle facade and exact-bound non-serializable terminal ACK
  authority. R1 authenticates and exactly compares the current on-disk seal
  before frontier refresh and again before a no-advance ACK mint; deleted,
  corrupt or valid-but-different seals fail stop. Real SIGKILL witnesses cover
  accepted, dispatch, unknown-effect, durable-outcome, finalized and sealed
  crash states; B-046 now fsyncs a test-only provider-effect witness before its
  during-effect barrier and proves redelivery does not invoke it twice;
  correlated sequential CANCEL is reconstructed from source-bound Stage 5G and
  Stage 6 history. B-043..B-051 and B-054..B-056 are candidate-implemented.
  B-052/B-053 remain pending for d-c real-Redis restart evidence. Acceptance
  opens only Stage 7B-d-b atomic Redis ACK/DLQ + XACK; d-c remains closed.
- Stage 7B-d-b-R1 is independently accepted and closed at
  `e0bf9b7d9eb209e19b875f199511a493ddcd0da9`. It adds one private
  owner-mediated, Lua-atomic Redis primitive for ACK or redacted permanent
  pre-Stage6 poison DLQ publication plus source `XACK`. Stable entry markers,
  request-level canonical ACK markers, exact PEL preconditions, response-loss
  retry and entry-scoped unresolved settlement health are exercised against
  isolated real Redis. R1 separates stable terminal-request identity from the
  dynamic seal authority and requires opaque canonical Stage 7A poison
  evidence; a valid command cannot be caller-labelled as poison.
  Rows B-057..B-063 are accepted/closed.
- Stage 7B-d-c-R2 is independently accepted and closed at
  `2b6371adb905654e0ddd8b6714159bcef737b577`; R1 at
  `9b98c360e1153e79971b5935d03fd0a0bdd1f4f4` was not accepted. It composes the
  recovery owner and atomic settlement backend into an isolated paper Redis
  consumer with per-boot identity, bounded old-PEL reclaim, durable PEL
  reconstruction, independent source/claim freshness, external task
  supervision and storage/seal-aware composite readiness. Real-Redis restart
  evidence closes rows B-052/B-053 and B-064..B-070. R1 restores deterministic Stage 7A
  pre-Stage6 ACK semantics with zero Stage 6 mutation, adds a real-service
  positive `PaperReady` witness and one child-process Redis old-PEL reclaim
  witness. R2 adds a read-only pre-admission request-marker guard: changed
  marker-only history remains pending before Stage 6/provider, while exact
  history emits only an atomic duplicate ACK. Stable command hash and canonical
  ACK stream/output are validated; incomplete legacy markers fail closed.
  Every FINAM/live surface stays closed.
- Stage 7B-e R1 at `422bd1a8b45bfd3397aa588f914494cc11f5c401`, R2 at
  `8cc72f148032bedda6a0ef86f6edda2c1394abc7` and R3 at
  `d501d62543cde890bfbb8d8ea0dc878e28a711b2` were not accepted. R3 closed the
  intended production-prefix B-079 mutation but retained a suffix-after-tests
  scanner gap. R4 required the exact changed-path set and exact full-file
  SHA-256 for all six allowed crate deltas, plus before-test and after-test
  hidden-Stage8 mutations. R4 was independently accepted at
  `a1044e0dbe324c722b637498ca80ffafd9f0cbee`; Stage 7B is formally CLOSED.
  The final accepted evidence contains
  no execution behavior: exact normative X01-X20, the mandatory inherited Stage 7A
  full gate, complete file/Redis/subprocess evidence and the 80/80 proof map
  with 59 aggregate negative cases.
- The Transition Gate 7→8 R3 specification is the active design-only candidate
  on branch `gate7-to-8-spec`. Candidate `4d1106e` was rejected as an
  acceptance package while its architecture was retained. R1 `f7afc1c` closed
  the original findings but was not accepted because CANCEL 401 and
  same-durable-request re-execution after `DefinitelyNotSent` were not pinned.
  R2 closed both gaps but was not accepted because its post-acceptance
  transition authority simultaneously opened broad Stage 8A implementation
  and described Stage 8 implementation as closed. R3 closes only that
  governance contradiction and retains the current
  official FINAM contract snapshot, sole-builder rule, Day-only TIF,
  endpoint-specific outcome tables, closed `ProvenNoMatch`, exact kill-switch
  semantics, 69 mandatory rows and 36 negative mutations. It freezes the
  protected capability, operator arm,
  MARKET/LIMIT/CANCEL mapping, ambiguous-outcome reconciliation, max-one micro
  budget, allowlists, limits, kill switch, single-broker ownership and required
  evidence. Independent R3 acceptance opens only Stage 8A-0 current FINAM
  contract refresh/freeze for docs/evidence/checkers. Stage 8 production Rust
  and 8A-1 through 8A-5 remain CLOSED; Stage 8B real execution requires another
  gate.
- FINAM runtime POST/DELETE, broker network dispatch, runtime-live, real
  strategy orders and native Stop/SLTP/bracket remain CLOSED.
- Stage 7A permits at most one non-final command lifecycle per strategy
  instance without exceptions. A source-correlated CANCEL is admitted only
  after the target PLACE request has an explicit final disposition while its
  broker-order identity remains available. Stage 7A constructs no fresh broker
  truth, so fresh-truth temporal rows are explicitly closed-surface N/A here.

### Historical accepted transition record

- Stage 5G-h and Stage 5G were independently accepted and closed at
  `013e63bbee57c4f2d00a0587e9343ab623efba0d`. Transition Gate 5→6 is the
  current planning/authority target. It defines the broker-neutral durable
  identity chain, single persistence ownership model and crash-window policy;
  it contains no Stage 6 production implementation.
- Stage 6 remains closed until independent Transition Gate acceptance. Stage
  7+, Redis live consumers, FINAM execution, broker dispatch, runtime-live and
  real orders remain closed.
- Stage 5G-g was independently accepted and closed at
  `ee0505dfee71f043f3185c16cbdd563e3b36a6c1`. Its exact 54-row artifact SHA-256
  is `0f6698a7256537596071eef762f7d623050d1a1ec3023ecafc9b3799e9ba8bf0`.
- Stage 5G-h added no lifecycle
  behavior: it pins the accepted artifact byte-for-byte, rechecks every row
  hash, produces ACK/order-position/protective evidence from independent
  concurrent source adapters, freezes timer/restart witness tuples and records
  the authority digest inventory. Stage 6 and all live surfaces remain closed.
- Stage 5G-f was independently accepted and closed at
  `12af52d23218c67bc15b7b79835790e40834dfbb`.
- Stage 5G-g freezes the exact
  54-case lifecycle matrix in one deterministic artifact: 10 ACK, 16
  order/position, 8 timer, 12 restart and 8 protective rows. ACK and
  order/position use narrow source-produced artifact adapters; protective rows
  reuse the accepted Stage 5G-f runtime artifact; timer/restart remain bound to
  and executed through their exact accepted witnesses without fabricating
  unavailable runtime fingerprints.
- The Stage 5G-g gate proves debug/release artifact identity, exact scenario
  ordering and closed live surfaces. Stage 5G-h strengthens the aggregate
  evidence boundary; only its independent acceptance may close Stage 5G and
  open the separate Transition Gate 5→6. Stage 6 is not opened automatically.

- Stage 5G-e-d-c R3 was independently accepted at
  `c38d2e44e083e39552ea716823e43ebae775b881` and pushed to `origin/main`.
  It closes the exact source-proof field-map gap for fresh-truth application:
  constructor assignments are machine-described, mutation-sealed and
  independently source-oracle checked. Stage 5G-f is now the active allowed
  functional slice.
- Stage 5G-f is a paper/mock protective-completion implementation candidate on
  direct base `c38d2e44e083e39552ea716823e43ebae775b881`. It owns only Mean
  Reversion target/stop completion from exact protective broker/runtime
  feedback plus complete flat position truth for the eight frozen GPRT
  scenarios. It does not open FINAM native stops, SLTP/brackets, HTTP
  POST/DELETE, Redis live consumers, broker dispatch, runtime-live, real orders,
  Stage 5G-g/h or Stage 6.
- Stage 5F-e aggregate acceptance was independently accepted at
  `fb8245e2f91cfc1678548a1228e8558d9adc2181`; Stage 5F is formally closed.
- The immutable closure facts are recorded in
  [stage5f-closure-descriptor.json](stage-5/stage5f-closure-descriptor.json).
- Stage 5G is the next allowed functional slice, limited to paper/mock
  ACK, order, position, timer, restart and lifecycle-reconciliation work.
- Stage 5G-a is independently accepted at
  `011fd4b7baaa41fffdad7d3c28e463b7977f5989` on `stage5g-lifecycle`.
  Its accepted plan inventories the existing Stage 5C/5D and Broker Core
  authorities and freezes a 54-case lifecycle matrix.
- Stage 5G-b is an implementation review candidate. It adds one linear,
  paper-only mock ACK session, delegates pending-state policy to Broker Core,
  and invokes only the existing Stage 5C-i ACK facade after a complete
  callback-safe vector. Timeout, unknown-pending, missing broker ID, unproved
  expiry, unsupported duplicate and error outcomes remain retained without a
  runtime callback. Stage 5G-c remains blocked pending independent acceptance
  of this implementation.
- Stage 5G-b R1 is an implementation review candidate on immutable base
  `b6f4194769ce0f6c00a82361eba57dc3ed07e55c`. It binds the exact redacted ACK
  projection into fingerprint schema v2, makes contradictory no-send evidence
  fail closed, requires exact duplicate identity, admits only source-authenticated
  Market intents, and uses one deterministic state machine in debug/release
  evidence and in the linear Stage 5C production wrapper. Public Limit/Cancel
  admission remains `NotYetSourceAuthenticated`; no Stage 5G-c surface opens.
- Stage 5G-b R2 is an implementation review candidate on immutable predecessor
  `00d158978904c177828ff2a330b1f3c1bfb4bb10`. It makes exact no-send proof
  dependent on prior lifecycle provenance, preserves observed broker-order ID
  continuity, adds a non-decreasing ACK-time watermark to fingerprint schema
  v3, and exercises the public Stage 5G wrappers against a real linear Stage 5C
  settled capability. Stage 5G-a and R1 remain pinned by detached snapshot
  gates. Stage 5G-c remains blocked pending independent R2 acceptance.
- Stage 5G-b R3 was independently accepted at
  `92f57c7831d8a15fb2e37668d3b07f1ccea03af7` on immutable predecessor
  `d03f6e5e88fb853290457d6d6dac08f21c2cf28b`. It binds the full current
  lifecycle fingerprint into transition schema v4, so post-resolution
  duplicate ACK sequence/count/time watermark cannot collide. Pure and public
  production-wrapper witnesses distinguish `T+20` and `T+30` duplicate
  histories and their `T+25` continuation behavior without repeating Stage 5C.
  The accepted handoff required `origin/stage5g-lifecycle == HEAD`; P0/P1 were
  empty and Stage 5G-b is formally closed.
- Stage 5G-c is an implementation review candidate. It adds canonical Broker Core
  order/trade/position convergence around the ACK-resolved capability, keeps
  active/partial evidence callback-free, and delegates only terminal-complete
  vectors through the existing Stage 5C-j callback boundary. Stage 5G-d remains
  blocked pending independent acceptance of 5G-c.
- Independent review rejected Stage 5G-c R1 at
  `16591e819c571aa2ccb8e4b0d087d28c84090415`. The only authorized successor is
  Stage 5G-c R2-a authority recovery. R2-a restores the exact frozen Stage 5F
  semantic route, confines the required Stage 5C source projection to
  digest-pinned crate-private read-only regions, and keeps the accepted Stage
  5G-a inventory immutable. The rejected R1 convergence semantics are not
  accepted and their five public witnesses are explicitly deferred until R2-b.
  R2-b requires a separate independent ACCEPTED verdict for R2-a. Stage 5G-d,
  Redis, FINAM transport, runtime-live and real orders remain closed.
- Stage 5G-c R2-a was independently accepted at
  `c6ae2bdaea2575dd41e6da00acad5c231f3c7572`. R2-b is now an implementation
  review candidate pinned to that exact detached authority snapshot. It adds
  monotonic Market entry/exit position progression, explicit target Market
  order-state policy, transactional pre-terminal source authentication,
  exact-correlation watermarks, vector-order-independent broker evidence and
  five non-ignored source-reachable production witnesses. Exact source limit
  price and Replace fields are not present in the accepted Stage 5C projection;
  extending that projection remains blocked pending a separate authority
  review. Stage 5G-d and all live surfaces remain closed.
- Stage 5G-c R2-c-a at
  `581f4f6021dd781e7a5db9177be05feb7d94b12a` was rejected as submitted: its
  exact terminal MARKET evidence validator was retained as useful work, but
  the no-callback completion left stale pending/position state while returning
  a false timer-ready type-state. The only active successor is R2-c-a R1.
- Independent review rejected Stage 5G-c R2-c-a R1 at
  `d1b3116ef0b2bdcedbcfd1888f78b2d301a3c654` as submitted while retaining its
  validation and state-coherence direction. The only authorized successor is
  R2-c-a R2.
- Stage 5G-c R2-c-a R2 is a review candidate on that exact predecessor. It
  rejects Canceled/Expired full fills before mutation, binds terminal evidence
  to the real source-owned owner/cycle payload, applies ACK/position/escrow work
  to an isolated transaction candidate, and uses canonical broker-evidence
  time for bracket grace. Inside grace it preserves the timer and returns
  `ReadyForTimer`; the deterministic timer later escrows the residual Exit.
  Ten focused witnesses run through accepted Stage 5F semantics and Stage 5G-b
  Accepted or Submitted→Recovered ACK lifecycle. A separately pinned local
  test clock also removes inherited weekend dependence from three Stage 5E
  parity fixtures without changing production time authority. R2-c-b remains
  closed.
- Independent review rejected R2-c-a R2 at
  `3d995af48e88588909e11505fdefc826ff8f66ce` as submitted because its grace
  decision mixed a local millisecond timer with broker source seconds. The only
  active successor is R2-c-a R3. R3 preserves the exact R2 transaction boundary
  but captures `BrokerTruth.received_ts.timestamp_millis()` before validation,
  so timer origin and decision watermark share the local receipt-clock domain
  and exact precision. Six source-reachable witnesses cover same-second
  post-start receipt, true stale receipt, delayed post-grace receipt, fresh
  snapshot retry, deterministic replay and inherited full-fill/rollback.
  R2-c-b and all live surfaces remain closed.
- Stage 5G-c and its exact replay-package identity are independently accepted
  and closed at `d7561e6f36d01aea3d0dd67892800fbb6ac0a716`.
- Stage 5G-e-d-b R5 was independently accepted at
  `2b2bcc671c68722b3b84b914b785ffcb83f6802d`. Stage 5G-e-d-c is the current
  implementation target. It consumes one accepted fresh-truth reduction,
  applies an owned candidate through the canonical order/position core, and
  returns only an authenticated clean-process restored capability. Replay
  Policy B is fixed: ExactReplay stays disabled and no external ledger is
  introduced. Redis, FINAM, dispatch, callbacks, runtime-live and real orders
  remain closed.
- Stage 5G-e-d-c at `18240b26a5bea77ea71c851f72a644706a7e0b57`
  was held for R1 authority hardening. The R1 implementation is one direct
  successor on `stage5g-lifecycle`: it makes the validated post-application
  token linear and opaque, independently derives candidate/post/restored
  semantic projections, cross-binds application evidence, and exercises all
  14 real failure boundaries plus GRST01–GRST12. Its current mutation evidence
  is 60/60 (424/424 including the predecessor). This remains an in-memory
  paper boundary: there is no external durable journal, fsync/CAS, callback,
  Redis, FINAM, broker dispatch, runtime-live or real order authority. Policy B
  continues to disable ExactReplay.
- Stage 5G-e-d-c R2 is the current closure patch on top of
  `67e13aeecd3bf0dc33e570770b0e4b90f5fec0cf`. R2 keeps the accepted R1
  application architecture but adds a private linear application-source proof,
  field-by-field source/evidence validation, source-bound `captured_at`, a
  two-phase finalized post-application token, final authority over
  `post_restart_package_fingerprint_sha256`, restore-side post-package
  fingerprint recomputation, and real serializer/reconstruction/Policy-B
  failure phases. All live, Redis, FINAM, callback, broker dispatch, real order
  and Stage 6 surfaces remain closed.
- Independent review of R2 at
  `95901eb9bf19e103e9acb82fb9726708f356b4cd` confirmed the production mapping
  is semantically correct but held acceptance because the checker did not
  mutation-seal every source-proof field assignment. Stage 5G-e-d-c R3 is the
  current narrow review candidate on top of `95901eb...`. R3 adds the
  machine-readable source-proof field-map descriptor, exact constructor
  assignment checking, direct production source-map negative mutations,
  independent source-oracle GRST02/03/04/11 witnesses, nonzero history-count
  oracle coverage, parent revision/package-instance cross-binding, and R3
  handoff/gate scripts. It does not open Redis, FINAM, callbacks, broker
  dispatch, runtime-live, real orders, Stage 5G-f or Stage 6.
- Stage 5G-e-d-a R6 was independently accepted and closed at
  `4ece2c7c83ca5575dbca306b5fa29a48dae2bd47`. R1 at
  `9a3221602a902bc6207418f0131665a039d62768` closed the substantive freshness,
  semantic position, identity construction, order-shape and replay-lineage
  defects but was rejected because its current-HEAD checker was not a strict
  superset of the inherited contract. R2 binds exact ordered GRST/disposition/
  operational-field arrays in both JSON and Rust, mutation-protects every row
  chronology class, and applies one no-whitespace/no-control canonical token
  grammar to all Stage 5G identities. R2 at
  `8384a13bc8b7babcb11f6f5bb0f717f1a6c70388` was substantively correct but
  rejected because its current-HEAD checker omitted inherited guards, its
  reducer mutation changed only JSON, and it did not freeze ordered `ALL`.
  R3 added the explicit inherited-invariant inventory, missing focused witnesses,
  a real Rust reducer mutation and exact ordered `ALL` enforcement, but its gate
  remained bypassable through aliases and omitted inherited contract/compound
  guards. R4 froze the accepted production prefix, bound the exact contract and
  closed-surface maps, added alias-aware diagnostics and completed test-only
  witnesses, but its checker did not seal suffix or sibling Rust authority.
  R5 changed no Rust source and froze the complete 19-file runtime-core `src`
  set, but did not cover alternate Cargo target roots or repository-local Cargo
  wrappers. R6 changes no Rust or Cargo semantics: it freezes the full accepted
  R5 project tree outside an exact ten-file allowlist, Cargo manifests/lockfile,
  workspace topology and all 23 runtime Rust targets. The first Stage 5G-e-d-b
  implementation at `8a02f2a6b6e27587539d1e4e4717301bf010e6a1` was rejected:
  it did not bind the complete operational identity or replay lineage to the
  authenticated restart, accepted a trade when one ID matched but the other
  conflicted, calculated post-position from zero, and had incomplete terminal
  status guards. Stage 5G-e-d-b R2 at
  `c5f84bbcf7c1b44c1eac9c2e99857834d333a4c4` was rejected on source LIMIT
  price authority, cancel identity, historical-row partitioning and semantic
  refresh. R3 at `f9bc372f7ad5a56514ce1d6ad7ffd4f54097bb28` was rejected on
  global no-slot history, canonical flat semantics, cancel target authority
  provenance and immutable target-order payload monotonicity. R4 at
  `66c5fbd2518ec2e7398c88bb59cc7e4dae3ce1bd` closed those findings but was
  rejected because exact Rejected/Canceled/Expired truth still created a new
  candidate, safe same-status Canceled/Expired late fills were blocked, and
  missing-owned outcomes lost classified history counts. R5 is the accepted
  reducer predecessor for e-d-c. It retains the R2 restart-owned
  authority for all twelve operational identity fields, conservative replay
  hints without `ExactReplay`, account-wide order safety, source-action and
  monotonicity checks, exact GRST06/GRST11 separation, target identity conflict
  handling and temporary integral-lot-only source admission. It also adds
  restart-bound operational/replay commitments, exact target identity,
  typed intent plus canonical integral Decimal projection, shared exact trade linkage and
  a fail-closed status × fill × completeness matrix. R4 retains the R3 policy that fails all
  source LIMIT recovery closed pending canonical Decimal/tick price authority,
  separates cancel command from target-order identity, ignores and counts only
  unrelated terminal/history rows, uses semantic GRST06 equality without
  receipt timestamps or volatile PnL, and requires complete exact pre-position
  truth for Working/New. R4 globally partitions harmless terminal/trade history
  before GRST01/GRST07, carries history counts without a candidate, canonicalizes
  complete empty and explicit-zero positions as flat, derives cancel target
  client authority only from accepted target-order evidence, and rejects drift
  in every immutable target-order field before lifecycle progress. R5 makes
  exact Filled/Rejected/Canceled/Expired re-observation one generic GRST06
  no-candidate path. It permits GRST11 only for same-status Canceled/Expired
  added immutable trades with exact fill sum, source intent and canonical
  position convergence; Rejected fills, cross-status transitions and all
  regressions remain blocking. Missing-owned and terminal-conflict outcomes now
  retain already classified history counts. Authenticated owning
  fixtures exercise export/restore/validate/bind/reduce and GRST01–GRST12;
  multi-trade row order and parallel evidence are deterministic. It still
  cannot invoke a callback, publish Redis data, use FINAM/HTTP or dispatch an
  order. Its accepted output is now the sole input authority for the active
  Stage 5G-e-d-c review candidate described above.
- Stage 5G-e-b at `cbe4044bbca8303a7852d225364ec5cf89f02386`
  was rejected as submitted because ExactReplay advanced the committed
  checkpoint without synchronizing the continuing Stage 5G-c session. R1 at
  `1621307a6012fa1f9dcbc89a59651c801f6cc26f` fixed the current-package path
  but was rejected because historical exact replay still entered NewPackage
  chronology and current-slot preflight. R2 at
  `6995f8dd2ac226eff33b781f575927361fdc2c45` is independently accepted and
  closes Stage 5G-e-b. Stage 5G-e-c R1 at
  `e269b709d2c3e1a2d3892a88099585bce12d0778` was rejected as submitted because
  its package tests did not reseal the nested lifecycle authority and its
  TimerReady summary/checkpoint lacked source-settlement authority.
  Stage 5G-e-c R2 at `f2f5b1508171632d2e4b211eae79ee6bf3b18178` was rejected
  because all lifecycle commitments still lived inside one rehashable Stage 5G
  extension. Stage 5G-e-c R3 at
  `2394dbcd15d953e1799e07f7c903fdb3b072fc3f` was rejected because its Stage 5D
  anchor remained inside the same coherently rehashable package trust domain.
  Stage 5G-e-c R4 at `3a9fd1106a064ed6c29b1a378cbc02da90b2efc1` was
  rejected because its keyed commitment did not include the complete Stage 5D
  package semantics. Stage 5G-e-c R5 is the only current implementation review
  candidate. It authenticates one versioned canonical semantic projection of
  the complete Stage 5D + Stage 5G restart package with HMAC-SHA256 under an
  opaque operator-managed key that is never stored in the package and is
  zeroized on drop. Package schema/checkpoint state, revision/generation,
  timestamps, source build, semantic/private runtime state, watermarks,
  recovery indexes and riskgate persistence/evidence are covered; only
  circular transport checksums and the HMAC field itself are excluded. Twelve
  coherent-reseal attacks recompute every ordinary checksum and unkeyed hash
  while retaining the old tag, and all fail at the keyed boundary before
  runtime mutation. R5 retains the R4 removal of duplicate TimerReady
  summary/checkpoint copies, persists the versioned recovery receipt projection
  and recomputes its identity. Its acceptance witness coherently reseals every
  unkeyed source/lifecycle hash, Stage 5D anchor, extension, envelope and package
  checksum after mutating summary, history, recovery and checkpoint; restore
  still fails at the keyed commitment boundary. The accepted
  owning exact-replay proof carries the old
  and new checkpoints plus exact canonical evidence, updates the live session
  through the same canonical Stage 5G-c metadata authority, and proves both
  `A→B→exact A→C` and inherited-old-request replay chains. Replay identity and
  fingerprint classification now precedes NewPackage-only continuation,
  current-slot and broker-state checks. Only local sequence and duplicate count
  may change during exact synchronization; slots, identity ledger, BrokerTruth
  receipt watermarks and callback state remain fixed. All public commit
  authority now performs hard checkpoint validation in release builds. The
  accepted Stage 5C callback authority remains byte-pinned to
  `d0494537d7c1739a16350b2d28f71b304165c812`. The new linear clean-process
  boundary consumes one of four supported Stage 5G capabilities, emits only a
  checksummed Stage 5D package, drops the source, and reconstructs semantic,
  private and riskgate state in a freshly configured runtime. Fresh
  BrokerTruth reconciliation and GRST01–GRST12 remain pending; Stage 5G-f
  remains closed.
- Stable macro-roadmap Stage 5 remains active while Stage 5G is incomplete.
  Stage 6 durable command-chain work is not opened by the Stage 5F acceptance.
- Real FINAM `POST`/`DELETE`, Redis live command consumption, runtime-live,
  unattended execution and real orders remain forbidden.

## What exists

- Broker-neutral core contracts for orders, trades, positions, market data,
  readiness, broker truth, runtime host lifecycle, and paper runtime state.
- Stage 3 market-data parity contract is accepted/closed to strategy-input
  level.
- Stage 4A broker-truth bootstrap plan/evidence schema and Stage 4A-1
  plan/schema alignment are accepted as foundation.
- Stage 4B existing broker-truth type inventory and v2 alignment decision is
  accepted.
- Stage 4C validated broker-truth bootstrap wrapper and validation is accepted.
- Stage 4D FINAM read-only broker-truth mapper/source normalization is
  accepted.
- Stage 4E broker-truth to runtime bootstrap application evidence is
  accepted.
- Stage 4F dirty-start / explicit adoption / manual-intervention policy is
  accepted.
- Stage 4G runtime lifecycle ordering evidence is accepted.
- Stage 4H paper/mock runtime-host bootstrap integration tests are accepted.
- Stage 4I redacted operator-facing bootstrap evidence report is accepted.
- Stage 4J FINAM Stage 4 report assembly bridge is accepted.
- Stage 4 macro-stage is accepted/closed as the broker-truth bootstrap
  foundation. The next active macro-stage is Stage 5 — real strategy semantics
  attachment.
- Stage 5A semantic inventory, source provenance, callback/state/configuration
  ledger and evidence schema are a review candidate. No strategy code or live
  execution surface is added by Stage 5A.
- Stage 5B-1 pure Hybrid semantic-kernel import is accepted. The new
  `strategy-runtime-core` crate preserves the frozen model/orchestrator/riskgate
  source and tests but does not include the integrated runtime wrapper.
- Stage 5B-1a immutable correspondence, exact integrated-wrapper oracle and
  active high180 profile hardening are accepted.
- Stage 5B-1b structural freeze hardening and the Stage 5B-2 integrated-wrapper
  semantic inventory are accepted. Workspace membership, crate
  target configuration, library root and the complete Cargo/Rust target set now
  fail closed through parsed TOML plus content/path locks. Bracket
  terminal-reconciliation execution-status matrices, timeout suppression,
  mixed clock domains and source-compatible transient restart behavior are
  inventoried and fixture locked.
- Stage 5B-2a separate wrapper correspondence manifest and broker-neutral
  callback/state boundary hardening are accepted. The map
  matches the exact 15 source overrides and six generic seams, defines lossless
  Hybrid ACK/order/stop/position/bar/context/bootstrap contracts, requires
  context-complete callback inputs, validates attribution/bootstrap
  consistency, and applies an exact parsed-workspace wrapper activation lock
  under the accepted trusted-toolchain/clean-repository threat model.
- Stage 5B-2b exact mechanical wrapper import and public boundary closure are
  accepted. The wrapper is copied and compiled only in
  `strategy-runtime-core`, preserves all source tests, and uses broker-neutral
  request/order/stop identities. Its source-compatible host seam is
  crate-private; the only downstream callback path is the typed
  `BrokerNeutralHybridStrategy` facade, which rejects non-final/non-M10 bars and
  context/payload/target instrument mismatches before state mutation. Runtime
  host attachment, FINAM command consumption and live/send remain disabled.
- Stage 5C-a paper/mock host admission provenance/expiry hardening is a review
  accepted. It accepts only one opaque canonical Stage 4E→4I evidence bundle,
  stores the exact applied snapshot and minimum required-source expiry, rejects
  future or stale evidence at admission time, and binds the complete target
  `InstrumentId`, account scope and instrument price step. It invokes no
  strategy callback and attaches neither a runtime host nor an intent sink.
- Stage 5C-b linear bootstrap-notification type-state is accepted. It
  consumes Stage 4 evidence into strategy-bound admission, then consumes the
  concrete strategy plus admission, rechecks expiry/config symbol/tick binding,
  passes only the exact admitted snapshot into `on_bootstrap_snapshot`, and
  returns `Stage5cBootstrappedPaperStrategy` owning that same strategy instance.
  Every later lifecycle step remains false; active target orders stay blocked
  until ownership-complete mapping is accepted.
- Stage 5C-c runtime-state restore facade hardening is accepted. It
  validates provenance and loads persisted state before exact broker bootstrap,
  matching the ALOR lifecycle, then emits exactly one restored-state callback.
  Quantity/side and broker-owned order-ID postconditions preserve broker truth;
  positive legacy ALOR numeric IDs are genuinely normalized only under an
  explicit policy. Warmup, recovery, bars, intents and execution remain closed.
- Stage 5C-d canonical history warmup facade is accepted. It consumes
  the restored type-state, rechecks evidence freshness and lifecycle timestamp
  monotonicity, and accepts only an opaque Stage 3 provenance/gap-proven batch
  of exact-target final chronological M10 history with no future timestamps.
  It returns an opaque warmed type-state. Recovery, semantic bars, intent sink
  and all execution surfaces remain closed.
- Stage 5C-e pending-stream recovery facade is accepted. It consumes
  the warmed type-state, accepts only complete opaque recovery evidence,
  deterministically deduplicates replayed stream entries and rejects callback
  intents. Semantic bars, intent sink, runtime host and execution remain closed.
- Stage 5C-f first semantic-bar facade is accepted. It consumes the
  recovered type-state and a Stage 3-accepted final M10 capability, captures
  generated intents in an opaque paper result, and attaches no sink, Redis
  command stream or broker transport. Timers and execution remain closed.
- Stage 5C-g paper intent settlement/escrow is accepted. It consumes semantic
  results, validates captured intent shapes and returns an opaque state-bound
  batch without Redis, sink, transport or send.
- Stage 5C-h controlled next-bar loop is accepted. It advances only from
  settled zero-intent batches, preserves unresolved nonzero escrow batches, and
  keeps timer, sink, Redis and broker transport closed.
- Stage 5C-i paper intent lifecycle / ACK escrow resolution is accepted. It
  consumes nonzero settled batches, requires exact ordered ACK coverage for
  captured request IDs, preserves full escrow and typed ACK outcomes, applies
  only broker-neutral ACK callbacks, and still leaves Redis, transport and
  execution closed.
- Stage 5C-j paper broker lifecycle facade is accepted. It consumes
  only Stage 5C-i resolved batches, maps active ACK outcomes to expected
  `Order`/`StopOrder`/`Position` paper evidence, blocks terminal ACKs with
  broker-state events, canonicalizes event sequence, deduplicates identical
  events, and keeps timer, sink, Redis, transport, FINAM command consumer and
  runtime-live closed.
- Stage 5C-k controlled paper timer facade is accepted. It consumes
  only fully resolved Stage 5C-j broker-lifecycle type-state, checks timer
  monotonicity against the ACK/broker-event lifecycle watermark, captures
  timer-generated cleanup attribution before callback mutation, and still keeps
  the timer loop, sink, Redis, transport, FINAM command consumer and
  runtime-live closed.
- Stage 5C-l timer-result settlement facade is accepted. It consumes
  only Stage 5C-k timer type-state, turns zero-intent timers into continuation
  checkpoints, and routes nonzero timer-generated batches back through Stage
  5C-i/5C-j without opening sink, Redis, transport or runtime-live.
- Stage 5C-m timer/bar continuation arbitration is accepted. It consumes only
  Stage 5C-l timer settlements, stores the exact millisecond timer checkpoint,
  allows one ready checkpoint to continue to either one later final bar or one
  later timer, preserves ready settlement on recoverable next-bar blocks,
  exposes the settlement only as an opaque public capability, and blocks
  generated timer batches until Stage 5C-i/5C-j lifecycle resolution.
- Stage 5C-n bounded deterministic paper-loop coordinator is accepted. It
  consumes one accepted Stage 5C type-state and one explicit event per call,
  accepts broker lifecycle only as a terminal-complete atomic Stage 5C-j batch,
  rejects incomplete working-only batches before callbacks while preserving
  ACK-resolved state for retry, settles callback-generated broker intents back
  into ACK lifecycle, delegates only to existing Stage 5C facades, preserves
  recoverable state where available, and keeps autonomous loops, Redis, sink,
  transport, FINAM command consumer and runtime-live closed.
- Stage 5C acceptance/API-freeze package is accepted and Stage 5C is formally
  closed. The closure freezes accepted 5C-a...5C-n slices, startup ordering as
  state-load/clean-prepare -> broker-truth bootstrap ->
  runtime-state-restored, the full paper-host type-state API, manifest
  self-completeness checks, the actual coordinator transition matrix, and the
  no-send execution boundary. Any future change to frozen Stage 5C API/source
  requires an explicit Stage 5C reopening review.
- Stage 5D-a/a2/a3 ownership and additive-extension design is accepted. Stage
  5D-b1 dual-baseline enforcement migration is accepted. Stage 5D-b2a adds the
  schema-only versioned persistence envelope/API surface: snapshot identity and
  revision metadata, write generation, per-family timestamp policy, canonical config
  fingerprint, account/instrument/profile/runtime binding, versioned semantic
  StrategyState JSON payload with a strict Stage5d-owned HybridIntraday schema,
  strict instrument binding, strict unknown-field decoding, checksum
  validation, lifecycle watermarks, typed broker-neutral recovery indexes,
  source-compatible runtime-private enums, runtime-private extension DTOs,
  riskgate ledger/materialized/outbox DTOs, source-exact runtime pending
  riskgate finalization payloads with source-producible weekday vector chronology, an opaque validated-envelope
  capability for future gates, deterministic fixtures,
  corrupt/version/config/unknown-field/semantic/timestamp/source-roundtrip/
  pending-lifecycle/recovery-index/riskgate-finalization negative validation,
  and full public Stage5d API-surface freeze enforcement. Stage 5D-b2b-a opens
  the first controlled runtime-private export/apply bridge, and Stage 5D-b2b-b
  adds controlled broker-truth bootstrap notification after private apply: exact
  loaded-capability/envelope pair binding, validated-envelope gated private
  extension apply, retained opaque restore evidence, retry-capable opaque block
  preservation, required cleanup retry state, full pending
  riskgate-finalization vector restoration, persisted-owned semantic projection
  binding, crate-private persisted-vs-clean load provenance, semantic/recovery
  provenance fingerprints, authoritative Stage 5D canonical config/version/source
  build binding, hashed riskgate seed/ledger identity in the canonical
  fingerprint, pending-entry source-shape/config exactness checks,
  checker-owned exact private-layout extension enforcement with negative cases
  for self-authorized semantic drift, source-private invariant preflight, and no
  authoritative working-set rehydration from persistence. Stage 5D-b2b-b treats persistence working sets
  only as hints, requires broker-truth position match, blocks missing expected
  working orders, blocks stop hints until stop-truth surface opens, and still
  fails closed on confirmed active target orders until ownership mapping opens.
  Recoverable bootstrap blocks can now retry only through
  `stage5d_retry_broker_truth_bootstrap(...)` with a fresh matching Stage 5C
  admission; cross-binding refresh attempts preserve the blocked capability and
  fail closed. Stage 5D-b2b-c adds validated authoritative riskgate ledger
  evidence plus riskgate projection injection through
  `stage5d_inject_authoritative_riskgate(...)` after broker-truth bootstrap and
  before runtime-state-restored. It rebuilds materialized state from
  source-compatible normalized ledger records, checks all
  `RiskGateProfileIdentity` fields against runtime config, blocks disabled
  riskgate-profile callback no-ops, validates ledger-tail hash, enforces
  durable outbox crash-consistency/idempotency identity, and supports controlled
  retry with fresh validated ledger evidence without repeating private apply or
  broker bootstrap. Stage 5D-b2b-c1-r8 closed the review hardening around the
  riskgate-injected capability. It distinguishes full authoritative, durable materialized and
  semantic-runtime frontiers; accepts only exact outbox-explained crash lag;
  requires semantic current-shadow session/PnL to match authoritative materialized
  evidence exactly; rejects negative zero at Stage 5D riskgate authority
  boundaries; validates that the current-shadow tuple is source-producible; and
  retains a deterministic no-I/O recovery plan in the opaque injected capability.
  The plan is bound to
  envelope/evidence/identity/generation and exposes only redacted
  count/completion/fingerprint diagnostics. Source-exact decimal canonicality,
  row-derived `seed_loaded`, exact runtime-pending evidence for every lagging
  runtime frontier and stepwise multi-row recovery-to-complete tests with replay
  checks are enforced. c1-r8 additionally restores the canonical immutable Stage
  5C closure manifest, represents riskgate codec changes through Stage 5D-owned
  controlled semantic extension evidence, validates later processed watermarks by
  the bound source runtime policy, and proves source-produced current-shadow
  positives without post-export editing. CI requires the 82-case Stage 5D harness
  plus the isolated marker-pinned 87-case forbidden harness with positive-baseline and
  self-protection checks. The forbidden harness supported worker contract is
  pinned at default/max four workers, 180-second per-case timeout and a
  75-minute CI timeout. Review
  handoffs remain fail-closed and commit-bound. Stage 5D-b2b-d1-r6 is the active
  runtime-restored acceptance-evidence/blocker-uniformity hardening candidate:
  it consumes only the
  opaque `Stage5dRiskGateInjectedPaperStrategy`, requires complete
  source-produced recovery evidence before the callback, delegates through one
  checker-pinned crate-private Stage 5C bridge, returns the exact
  `Stage5cRuntimeStateRestoredPaperStrategy` on success, preserves the input
  capability on pre-callback blocks, treats post-callback failures as terminal,
  rejects callback intents through the runtime guard before any debug assertion,
  enforces bootstrap-notification chronology before callback, and treats
  flat/long/short broker side truth as exact. The Stage 5D checker pins the
  crate-private bootstrap, riskgate and runtime-state-restored bridges to one
  definition and one production call-site each, with negative cases for direct
  calls, aliases, forwarding wrappers, function references, extra Stage 5D
  calls, missing intent guard, debug-assert-only guard, missing timestamp guard,
  missing exact side guard, missing source-produced Long/Short/realized-PnL
  restored-transition proof, missing single/multi-row recovery restored
  transitions, missing pre-callback state-fingerprint preservation, and missing
  compile-fail type-state guards. r4/r5 additionally pin genuine
  broker-position Long/Short positives through strict JSON round-trip,
  non-empty known-order and pending-request retention through strict
  round-trip, open-position side-mismatch blockers, explicit paper-only and
  non-acknowledged recovery-decision blockers, blocker ownership evidence, and
  source pre-bind exact-state proof. r6 additionally converts every
  representable pre-callback blocker to the common retained-capability helper,
  checks retained paper-only/runtime-host/intent-sink flags, adds a
  machine-readable blocker-ownership inventory, pins ownership drift through
  93 Stage 5D negative cases, and documents strict malformed payload ownership.
  The formal mutation policy is
  `controlled_validated_stage5d_apply_then_broker_truth_bootstrap_then_riskgate_injection_then_restored_callback_only`;
  Redis bridge, FINAM execution, broker transport, runtime-live and autonomous
  loop remain closed.
- Stage 5D final restart r2 is retained only as the canonical durable-package
  foundation. Stage 5D-final-restart-r3 now has exactly 21 accepted executable
  rows and 0 `todo_source_produced` rows in the mandatory positive inventory.
  The latest riskgate-recovery r1-r4 evidence closes the final three riskgate
  rows with a crate-private production recovery executor, typed checkpoint and
  final receipts, fresh reader reopen checks, pre/post-commit crash idempotency,
  persisted final-receipt equality, source-produced pending finalizations,
  exact summary goldens and Stage 5C warmup continuation. Aggregate Stage 5D
  closure r2 is accepted as the no-I/O persistence/restart/recovery-semantics
  foundation. Stage 5E-B3F is accepted and closed at
  `e14654f7129aa61011931306140a3bfefe2fcfbc`: the one private callback and
  settlement route is protected by the accepted B3F checker, immutable source
  pins, two complete semantic-region digests, the 580-case provenance harness
  and the eight-case production UI contract. Its descriptor remains a closure
  descriptor and is not repointed by later work.
- Stage 5F is accepted and closed at
  `fb8245e2f91cfc1678548a1228e8558d9adc2181`. Its lineage began with the
  inherited Stage 5F-a atomic-Hybrid entry contract, which has a
  separate descriptor and gate that first runs the accepted B3F checker and UI
  harness from the exact accepted source snapshot. Canonical CI fetches that
  immutable predecessor and uses the same detached-snapshot wrapper as handoff
  packaging for the inherited 580-case provenance matrix; it never applies the
  frozen Stage 5E gate to a Stage 5F head. Stage 5F-a-r3 executes the verified
  wrapper before any Stage 5F repository-owned harness and freezes the workflow,
  wrapper, gate, verifier and both negative harnesses as one accepted authority
  set. Stage 5F-a-r6 restores the R3 gate bytes, so canonical CI, inventory,
  entry checker, handoff checker and the actual gate carry one exact digest.
  Its protected-base, read-only `pull_request_target` authority workflow treats
  PR content only as data. Ordinary PRs preserve the R3 and protected-base
  roots; a dedicated, versioned rotation manifest can advance them only when
  the old base contract binds the exact base SHA, state generation, complete
  candidate `{git_mode, sha256}` bindings and a coherent gate digest. R7 reads
  the committed Git tree, rejects gitlinks/non-blobs/unsupported modes and
  mode-only authority drift, blocks all ordinary PR changes under
  `.github/workflows/**`, and permits only the exact base-authority workflow in
  a reviewed rotation while canonical `ci.yml` remains immutable. Rotation
  admits only Stage 5F governance/docs/fixture paths, never Rust or operational
  surfaces. The first hosted activation exposed an undeclared `rg` dependency
  in the forbidden-surface scanner; the negative harness failed safely rather
  than accepting seven undetected scanner mutations. Stage 5F-a-r8 is merged
  as the generation-2 authority repair and R8a is merged as its governance-only
  generation-3 amendment. The present R9 generation-4 candidate replaces the
  scanner's six `rg` searches with the already-required Python 3.11+ path and
  makes the worker's infrastructure check portable; it atomically rebinds only
  the paired Stage 5D freeze manifest/checker. Its full 87-case negative
  harness passes with `rg` absent from `PATH`. Schema and generation values are
  exact JSON integers (never `true` or a float), and the capability cannot be
  replayed after the generation-4 state. R9 itself changed no workflow,
  Cargo/Rust or operational surface. A bounded R9a CI-preparation patch then
  primes only the exact B3F snapshot's locked Cargo dependencies before the
  unchanged offline UI harness runs on a clean hosted runner; it adds no
  runtime, broker, transport or order path. GitHub
  activation still requires an independent approval after the latest update,
  strict up-to-date branch and no direct/admin bypass. It then
  admits only the existing
  IMOEXF `canonical_final_m10` paper route through the broker-neutral Hybrid
  runtime, high180/riskgate, the single Hybrid orchestrator, ordered semantic
  intents and B3F settlement. Full BO/MR/riskgate/arbitration parity is one
  state-machine acceptance matrix; no BO-only or MR-only slice can claim
  success. ACK/order/position/timer/restart feedback remains Stage 5G and
  same-input ALOR differential replay remains Stage 5H. Redis, FINAM, broker
  transport, dispatch, persistence opening, runtime-live and real execution
  remain closed.
- FINAM REST read-only/auth/client DTO and mapper foundation.
- FINAM WebSocket market-data shadow path for `BARS`/`QUOTES`.
- Closed-bar finalizer and FINAM M1-to-canonical-M10 paper runtime path.
- Paper-only hybrid runtime-state projection.
- ALOR-oracle seeded FINAM paper runtime state for IMOEXF hybrid parity:
  previous-day features, current-day features, `next_cycle_seq`, and riskgate
  summary can be seeded from the ALOR runtime state stream before paper
  processing.
- Guarded operator one-shot actual FINAM order harness for controlled
  `MARKET`/`LIMIT`/`CANCEL` micro checks.
- Durable order-path and endpoint-boundary design/evidence for guarded
  one-shot use.

## Still disabled

- Continuous runtime-live trading.
- `command-consumer-to-real-FINAM`.
- Strategy-runtime-to-real-FINAM order routing.
- Runtime `LiveReady` for FINAM.
- Stop/SLTP/bracket/replace/multi-leg.
- RI/RTS expansion.
- Any automatic live send from strategy intents.

## Current parity status

The FINAM contour is a paper/shadow parity stand, not a drop-in replacement for
the ALOR gateway/runtime yet.

Stage 1B hard-freeze scope:

- in scope: IMOEXF `HybridIntradayRuntime` paper/shadow parity;
- out of scope: USDRUBF `AlorUsdrubfHybrid`, RI Author41/42,
  `SessionGapStandalone`, generic `CancelSent`/`Done` migration,
  Stop/SLTP/bracket, runtime-live.

Stage split:

- Stage 1A is a draft/spec foundation: README/status/workplan, seeded bridge,
  and safety boundary.
- Stage 1B is accepted as the hard compatibility-freeze work for IMOEXF
  `HybridIntradayRuntime` paper/shadow parity: field-by-field mappings, Redis
  stream/group mapping, fixtures, seed-required policy, accepted ADR, and
  stronger evidence.
- Stage 2A is accepted and closed: runtime source migration inventory and plan
  for the accepted broker-neutral `BrokerOrderId(String)` path are complete.
- Stage 2A-final inventory completion added concrete `HybridIntradayRuntime`,
  `trade_ledger`, runtime command-builder, and ALOR cancel/replace DTO surfaces
  to the migration inventory.
- Stage 2B implementation plan is accepted. Controlled runtime source migration
  implementation proceeded paper/mock/local only, in small reviewable patches.
  Runtime-live and the real FINAM command consumer remain blocked.
- Stage 2B is closed as the runtime source migration contract/foundation after
  Stage 2B-11 acceptance report. Stage 2B-N patch gates were implementation
  safety gates inside Stage 2 and do not replace Stage 3 market-data parity or
  later macro-stages.
- Stage 2B-1 and Stage 2B-1a are accepted. Stage 2B-2 adds passive DTO/state
  migration contracts for old ALOR numeric order ids and broker-native string
  ids; it does not attach runtime-live or real FINAM command consumption.
- Stage 2B-3 is accepted. It validates passive runtime order maps and bootstrap
  working-order maps: map keys must match payload broker order ids, and missing
  known order ids become readiness/manual-intervention blockers.
- Stage 2B-4 is accepted as CommandAck / OrderEvent / TradeEvent lifecycle
  boundary foundation.
- Stage 2B-4a is accepted: explicit ACK status policy hardening is complete.
- Stage 2B-5 is accepted as passive RuntimeCaches / ownership tracking
  foundation.
- Stage 2B-5a is accepted: explicit order ownership / attribution hardening is
  complete.
- Stage 2B-5b core BrokerTradeId invariant is accepted.
- Stage 2B-5c broker-finam trade_id fallible mapping is accepted.
- Stage 2B-6 TradeLedger migration is accepted as broker-neutral foundation.
- Stage 2B-6a TradeLedger blocker lifecycle and duplicate fill replay hardening
  is accepted.
- Stage 2B-7 HybridIntradayRuntime-owned id migration is accepted as
  broker-neutral contract layer.
- Stage 2B-8 command builders / CancelOrder / ReplaceOrder DTO shape migration
  is accepted.
- Stage 2B-9 deterministic request-id stability is accepted.
- Stage 2B-10 combined paper/mock compatibility test pack is accepted.
- Stage 2B-11 acceptance report closes Stage 2B as broker-neutral runtime
  contract/foundation.
- Stage 3 followed Stage 2B and is now accepted/closed as market-data parity to
  strategy input level.
- Stage 3A is accepted: market-data parity plan and evidence schema are
  accepted as the planning/schema foundation.
- Stage 3B is accepted after Stage 3B-1 hardening: source-only market-data
  parity comparator contract, synthetic fixture tests, strict M1-only
  derivation, and publication counters that do not treat blocked candidates as
  strategy/model bars.
- Stage 3C is accepted after Stage 3C-1 hardening: source/report-only
  multi-bucket redacted report generator with explicit duplicate bucket
  normalization and no silent overwrite.
- Stage 3D is accepted as offline/source-controlled evidence collector
  foundation: controlled inputs, FINAM M1-to-M10 derivation, Stage 3C report
  invocation, source/session metadata, and redacted JSON artifact writing.
- Stage 3D-1 is accepted as recovery/session/input-gate hardening foundation:
  blocks failed or missing recovery, unknown schedule state, invalid ALOR oracle
  shape, invalid source archive hashes, and invalid session dates before the
  report can be treated as synchronized strategy-input evidence.
- Stage 3D-2 is accepted: recovery/session consistency hardening rejects
  `AttemptedAndComplete` unless replay was attempted, gap absence was proven,
  the first fresh live final bar was observed, and entry stayed blocked while
  the gap was unproven; unknown schedules must remain blocking.
- Stage 3D-3 is accepted as offline controlled operator-run input adapter
  foundation: it reads approved/redacted ALOR native M10 and FINAM final M1
  source files, validates source kind/session/instrument/finality, invokes the
  Stage 3D collector, and writes a redacted parity report plus counts-only
  operator summary.
- Stage 3D-3a is accepted as approved input schema/session-window hardening:
  approved input source schema is
  explicitly versioned as v2 and config/source `session_window_utc` is required;
  ALOR/FINAM bars outside the approved window are rejected before evidence is
  accepted.
- Stage 3E is accepted as recovery/gap evidence foundation: reconnect/gap
  recovery evidence wraps the broker-neutral market-data recovery report, proves
  entry is blocked while gap is unproven, keeps exit/cancel/repair unblocked by
  that entry guard, suppresses replay/overlap bars from strategy/model
  publication, and allows strategy input only after gap proof plus first fresh
  live final bar.
- Stage 3E-1 is accepted as recovery-report consistency and counter hardening:
  recovery report must be M10 strategy timeframe, recovery timestamps must sit
  inside the approved session window, reconnect summary/report phases must not
  contradict each other, and post-recovery publication counters must be
  arithmetically valid.
- Stage 3E-2 is accepted as replay-window evidence completeness hardening:
  `RecoveryComplete` now requires explicit replay-window evidence fields,
  positive replay bar count, valid replay-window ordering, and first fresh live
  final strictly after replay.
- Stage 3E-3 is accepted and closes Stage 3E: replay window must cover the last
  final strategy-bar watermark, recovery mode must match warm/cold attempt
  flags, and `checked_ts` must not precede the first fresh live final.
- Stage 3F is accepted as the Stage 3 market-data parity acceptance report.
  Stage 3 is accepted/closed as market-data parity to strategy-input level.
- Stage 4 was accepted/closed as broker-truth bootstrap into runtime. Current
  active macro-stage is Stage 5: real strategy semantics attachment.
- Stage 4A is accepted/closed as broker-truth bootstrap
  planning/evidence-schema foundation.
- Stage 4A-1 is accepted/closed as plan/schema alignment: the Stage 4
  breakdown is expanded to 4A–4J; existing broker-truth/runtime-host type
  inventory is required before coding; lifecycle-order, explicit adoption,
  ownership/correlation, and numeric freshness evidence are represented in the
  schema.
- Stage 4B is accepted as existing broker-truth type inventory and v2 alignment
  decision. It chooses reuse/extend/wrap decisions around the
  existing `BrokerTruthSnapshot`, `RuntimeHostBootstrapSnapshot`,
  `RuntimeBootstrapSnapshotDto`, FINAM mapper, M3f/M3g issue machinery, and
  broker-truth parity helpers.
- Stage 4C is accepted after P1 hardening and final adoption-count guard as a
  validated wrapper around existing
  `BrokerTruthSnapshot` and `RuntimeHostBootstrapSnapshot`, with broker-truth
  source status, safe schedule freshness semantics, strict adoption validation,
  stronger target trade correlation, freshness,
  ownership/correlation summaries, dirty-start/adoption disposition, restored
  runtime-state checks, external issue bridge, and closed safety boundary.
- Stage 4D is accepted as FINAM read-only broker-truth source-normalization
  into the Stage 4C validator. It adds explicit FINAM source evidence
  (`Present`, `Missing`, `Unavailable`, `DecodeFailed`, `Incomplete`),
  per-section freshness for positions/orders/trades/cash/instruments/schedule,
  target-bound schedule state handling, placeholder snapshot semantics for
  missing/unavailable/decode-failed source, and fixture-backed blockers for
  active/unknown target orders, unowned target trades, missing/ambiguous
  instrument identity, stale source sections, and schedule-symbol mismatch.
- Stage 4E is accepted as an application-evidence gate around validated broker
  truth. Runtime bootstrap notification is allowed only for an
  internally consistent `BootstrapReady` report; all
  incomplete/stale/mismatch/unknown-schedule/manual/evidence/safety statuses
  remain blocked, and contradictory `BootstrapReady` reports are rejected as
  `ValidatedBootstrapInconsistent`. Restored runtime state is accepted only
  after broker truth, cannot overwrite broker truth, target/account scopes stay
  separated, and live/execution authorization remains closed.
- Stage 4F is accepted as a dirty-start policy gate after Stage 4E. It carries
  full adoption evidence into the application/operator decision,
  evaluates position and order adoption separately, requires explicit
  attempted/allowed/applied adoption with exact broker-truth qty/count matches,
  requires Stage 4E application evidence to exactly match the canonical
  decision for the same validated report,
  treats runtime-owned active target orders as non-adoptable lifecycle truth,
  keeps non-target account-wide dirty state diagnostic by default, and still
  forbids runtime-live, real FINAM command consumption, POST/DELETE, and
  Stop/SLTP/bracket.
- Stage 4G is accepted as runtime lifecycle ordering evidence after accepted
  Stage 4E/4F. It requires canonical application/policy evidence, validates
  ALOR-compatible lifecycle order, suppresses final bootstrap notification on
  any lifecycle blocker, and still forbids runtime-live, real FINAM command
  consumption, POST/DELETE, and Stop/SLTP/bracket.
- Stage 4H is accepted as paper/mock runtime-host bootstrap integration tests.
  It emits a deterministic mock runtime event trace only after accepted Stage
  4G and emits no bootstrap/restore/warmup/pending events for stale broker
  truth, unknown schedule, manual intervention, noncanonical policy, invalid
  lifecycle order, live authorization attempts, or internally
  inconsistent/tampered Stage 4G lifecycle DTOs.
- Stage 4I is accepted as a redacted operator-facing bootstrap evidence report.
  It summarizes Stage 4C validation, Stage 4D per-section source evidence,
  Stage 4E application, Stage 4F dirty-start/adoption policy, Stage 4G
  lifecycle ordering, and Stage 4H mock runtime trace. Required non-present
  source evidence blocks the report; blocked reports carry an explicit reason
  chain and emit no runtime events. Runtime-live, real FINAM command
  consumption, POST/DELETE, and Stop/SLTP/bracket remain forbidden.
- Stage 4J is accepted as the broker-core/FINAM Stage 4 report assembly
  bridge. It builds the full Stage 4C→4I report from a FINAM Stage 4D read-only
  package using the preferred source-evidence path, not the synthetic
  compatibility builder. It remains report/evidence only.
- Stage 4 is accepted/closed as broker-truth bootstrap foundation. It provides
  the accepted read-only/paper evidence chain required before real strategy
  semantics can attach. It does not authorize runtime-live, real FINAM command
  consumption, POST/DELETE, or Stop/SLTP/bracket.
- Next active macro-stage: Stage 5 — real strategy semantics attachment.

Green / mostly closed:

- FINAM WS live market-data reaches Redis.
- Fresh M1 final bars can produce canonical M10 runtime input.
- FINAM paper runtime state can now match ALOR IMOEXF hybrid state on the active
  M10 bar after ALOR-oracle seeding.
- ALOR-oracle seed now preserves pending/deferred/safe-mode/protective-state and
  dirty-start/manual-intervention placeholders as explicit paper parity fields.
- `seed_required=true` can hard-block a parity run when the ALOR oracle seed is
  missing or cannot be parsed.
- Stage 5C is closed and Stage 5D has a final restart-closure r2 candidate:
  canonical source-owned export from the actual `HybridIntradayRuntimeStrategy`
  to a strict Stage 5D restart package containing both the persistence envelope
  and durable riskgate ledger evidence. The r2 path proves strict package JSON
  decode after source drop, package/evidence checksum validation, loaded-state
  binding, private apply, broker-truth bootstrap, authoritative riskgate
  injection, return to the Stage 5C restored capability, explicit history
  warmup continuation, durable crash/replay states and golden-vector
  determinism in paper/no-send tests.
- Safety flags remain closed in paper state:
  `live_orders_enabled=false`, `runtime_live_ready_enabled=false`,
  `command_consumer_to_real_finam_enabled=false`,
  `external_order_endpoint_enabled=false`, `stop_sltp_bracket_enabled=false`.
- The isolated Stage 8B paper VPS now runs Redis and the unseeded P0 runtime
  projection service. A reproducible Redis DB 15 synthetic smoke consumed ten
  contiguous final M1 bars, formed one complete M10 runtime input, committed
  one paper runtime-state batch, XACKed all ten source entries, left no PEL or
  DLQ entries, preserved operational DB 0 and cleaned DB 15. No FINAM request,
  full-trade token, broker dispatch, real order or Generation-2 private
  material was used.
- The same P0 boundary subsequently passed live read-only FINAM activation:
  every WebSocket generation revalidates `readonly=true` and market-data
  permission, final IMOEXF M1 bars form only complete M10 buckets, and the
  immutable review snapshot records 51 market-data rows and two committed
  runtime batches with PEL/lag both zero. This proves transport and projection,
  not ALOR strategy parity or a durable paper order lifecycle.

Amber:

- Full-session operator FINAM-vs-ALOR M10 evidence is still required before
  runtime-live/cutover decisions; Stage 3F closes the input contract but does
  not replace later same-session strategy evidence.
- Stage 4 makes validated broker truth and lifecycle ordering available as the
  mandatory foundation, but the real Hybrid strategy has not yet consumed that
  chain.
- Paper runtime projection has ALOR-compatible fields, but it is not yet the
  real ALOR hybrid BO/MR orchestrator.
- Riskgate state can be seeded/projected, but true riskgate ledger integration
  is not complete.
- Stage 8B P0 on the isolated VPS is active only for read-only FINAM
  transport/runtime projection. A separate `readonly=true` token is installed;
  it has no order capability and is revalidated on every WebSocket generation.
- Stage 8B-P1 durable paper lifecycle architecture, P1-a bootstrap/identity,
  the R1A semantic-commit addendum and P1-b R1 are accepted. Stage 8B-P1-c is formally closed
  and independently accepted at
  `3d08f84a4a01d08265120def697584c3e60bcd3c`: canonical final M10 is retained in
  a real Redis stream/group/PEL and drives the real Hybrid
  semantic facade under one owner, zero/one-intent state is covered by
  authenticated S1, and the exact RequestAccepted journal-ahead crash frontier
  is recoverable only from the same pending M10. A durable zero-intent S1 now
  restarts as an opaque ACK-only pending authority, verifies exact pending or
  already-acknowledged source state and never repeats the Hybrid callback.
  Eight subprocess/SIGKILL boundaries plus changed/missing/ACKed/colliding-M10
  and extra-suffix negatives are covered. Exact S1-bound Stage 7 command
  publication is atomic and response-loss-idempotent while the source M10
  remains pending. R1 separates fresh namespace initialization from
  verify-only attachment, reclaims one stale Ready PEL entry before fresh
  input, blocks ambiguous PEL and requires a continuous group frontier for
  already-acknowledged recovery. Stage 8B-P1-d0 is independently accepted at
  `0d59d54d42fc29ae7b31359c1ded8efbd3a348fd`. Stage 8B-P1-d1 is formally closed
  and independently accepted at
  `4abb2fd9807adeb47f164a4025c7ac44d33679f6`: one opaque source-produced
  decision/predecessor authority and one nonconstructible execution-bar
  authority gate the exact Stage6/7 dispatch binding and deterministic Market
  outcome. Same-bar, history/warmup, missing tradable interval, cross-day,
  stale/future schedule, multiple-candidate, identity-conflict and non-None TTL
  cases fail closed. The P1-d2 projection-field/timestamp annex R1A was
  independently accepted at
  `0cf1cd810a6ff479b69afb914db3b2aa2259593a`. It freezes complete Market Filled order,
  trade, target-position, event-scoped truth and exact matching ACK fields;
  source timestamps are the execution-bar open and receipt timestamps are its
  final M10 close. R1 forbids feedback before deterministic Stage6 outcome and
  Stage7 finalization, binds the prior paper position to authenticated Stage5
  `pre_position_qty`, assigns consecutive `seq_ack`/`seq_truth`, and freezes
  nonflat average price at Decimal scale 8 with `MidpointNearestEven`. R1A
  inserts the accepted `OrderPositionAwaitingCommitted` durable seal after ACK
  and before truth: pre-seal restart replays the exact ACK, while post-seal
  restart derives `seq_truth = seq_ack + 1` and applies truth only. Source XACK
  remains forbidden until the final post-truth seal is persisted and reread.
  Explicit commission is positive Decimal zero/scale zero, while gross amount
  and unrealized PnL remain unmodeled `None`. The P1-d2 Market feedback source
  implementation is independently accepted at
  `b8f09b5656bedf2c5b5828047a1fbbddbf988126`. It executes the exact
  retained canonical successor through deterministic Stage6/7 finalization,
  ACK, replacement S_ack, event-scoped truth, replacement S_truth and source
  XACK-last under phase-linear owners. Initial execution additionally requires
  an opaque source-produced Stage5E schedule authority; Redis cannot mint it
  and no synthetic trading window is used. Recovery continues only from the
  exact durable dispatch plus retained contiguous M10 and does not reacquire
  schedule authority. Six subprocess SIGKILL frontiers plus a separate
  sequence-pair crash boundary recover without provider/Hybrid replay. P1-d2
  source hardening at `93941b86b613a6d1e944dbd043362584aa2c79f7` and its
  governance closure at `bcd8db546104968dd0e48ab041e02acf6869d224` are
  independently accepted. The accepted P2 proof-strength closure uses an
  fsync-backed pre-kill pair marker and an exact comparison with the
  post-restart authenticated audit. P1-d3 design R0 at
  `74696d1eefc0453c41440f79b087cafebd0d7ab0` was held with three P1 and one
  P2 finding. R1 was independently accepted at
  `df330b2424199739ceb7c261321a5e5ee381c332`. The initial source candidate at
  `77f6887e98ab8f2be81ca195adac12ae4a7d82ed` was held with three P1 findings.
  The active source R2 correction review candidate retains its request/order
  split, fill-before-cancel,
  schedule-owned expiry, `S_cancel_recovered`, exact eight-shape projections,
  full Stage6-embedded outcome evidence and deterministic registry/hash/P1-d2
  migration. The P1-d3 book is carried in authenticated replacement packages;
  all eight fresh/recovery outcomes and complete ACK/order/trade/position/truth
  projections are checked in as independent byte/SHA-256 goldens. Filled
  position arithmetic now reuses the accepted P1-d2 reducer, including
  reduction/flip/flat and scale-8 rules. The actual Stage 5C host's optional
  target TCID is now resolved from the authenticated target BOID registry row;
  omitted TCID succeeds, supplied TCID must match, and a derived cancel DCID
  equal to the canonical target TCID fails before `DispatchAttemptRecorded`.
  Target-first restart uses the same optional-aware binding. Isolated Redis proves
  read-only successor observation with
  source XACK last. Two real subprocess/SIGKILL cases bracket
  `S_cancel_recovered`; restart also preserves the pending semantic slot and
  binds the replacement package to the exact post-`RequestAccepted` Stage 6
  checkpoint. Current-tree authority remains pinned to accepted P1-d2.
  P1-d4 exhaustive crash/replay, operational Redis DB0/VPS activation, FINAM
  send, broker dispatch, runtime-live and real orders remain closed.
- Stage 5D final restart r2 closure is still a review candidate until accepted.
  It proves the clean-process paper/no-send restart path through a durable
  package boundary and scenario inventory, but does not authorize Stage 6+
  durable command-chain work, command consumers or live execution.

Red / not yet implemented:

- Real ALOR strategy-runtime semantic attachment.
- Runtime command consumer under paper/mock ACK parity.
- Runtime-driven live micro.
- Orders/trades/positions streaming or polling reconciliation loop at ALOR-level
  maturity.
- Any default or implicit `i64` surrogate adapter for FINAM broker order ids.

## Required gates before runtime-driven live

### Stage 8B-P1-e R8 executable latch-seam design candidate (2026-09-09)

Stage 8B-P1-d4 is independently CLOSED / ACCEPTED at
`c2a9e1246dfdd59f3a6297268de907dedcb19903`. P1-e R0 design at
`7a186cd2ac78a57eff1ad8f24aa52b9dab82b68b` remains superseded. P1-e R1 design at `693fab351f099b5f16ebb73d4956918b34d8ea1e` is HOLD after independent review;
P1-e R2 design at `3aaed81da4f1a558b4d31f4d3a169ddceca61e6f` is HOLD.
P1-e R3 at `913424b73c5a83df2131a1f9a2901b78035bfc4c` is HOLD. P1-e R4 at
`98523fd009712883f73f9b5a15cb545c8e9f13ac` is also HOLD after independent
review. Its direct-child P1-e R5 at
`3232c2447fc8d6aec038ca518efa11dc4d7e959e` and P1-e R6 at
`c0d7ee4c10e4d060fd15ea31f4593adcb793642b` are HOLD after independent
review. P1-e R7 at
`7ebdcef45c1c55f4783bd6b2b1502ea78d4d97d7` is HOLD after independent review;
the active candidate is P1-e R8. R8 retains the typed linear Option A seam and
the 15+5 logical route partition while replacing the contradictory absolute
post-owner Redis-read ban with a no-second-delivery-acquisition rule. One
terminal permit may perform accepted XINFO/XRANGE/XPENDING verification and an
optional exact XACK; P1-d4 read-only publication revalidation is mandatory
after the permit. All 30 material route variants now bind their exact next
covering boundary, returned owner/disposition, PEL/XACK/timer state and latch
recheck. `Stage8bP1eShutdownIntentV1` preserves the initiating cause and exit
class through E18/E25. Active V8 has 279 rows and semantic registry V8 has 31
keys. R8 remains design-only. Independent acceptance authorizes only the exact
three-file I0 latch-seam implementation, whose acceptance must rerun the full
105-cell P1-d4 SIGKILL matrix twice plus P1-d2/P1-d3 regressions; the
deployable supervisor source implementation remains unauthorized. P1-f,
installation, operational DB0/VPS, FINAM POST/DELETE, broker dispatch,
runtime-live and real orders remain closed. The
nonblocking `0 < child_pid <= u32::MAX` hardening remains deferred.

1. ALOR runtime compatibility contract v1 accepted.
2. Runtime source adaptation vs binary-compatible adapter ADR accepted.
   Current accepted decision: runtime source migration to broker-neutral
   `BrokerOrderId(String)`; surrogate adapter remains forbidden without a new
   ADR.
3. Stage 3F accepted, plus any additional full-session operator parity evidence
   required by the later runtime-live/cutover review.
4. Broker truth bootstrap wired into runtime lifecycle.
5. Real hybrid BO/MR/riskgate semantics attached behind paper boundary.
6. Request-id/client-order-id/broker-order-id durable chain implemented.
7. Runtime command consumer proven in paper/mock ACK mode.
8. Orders/trades/positions reconciliation loop accepted.

Only after these gates should `command-consumer-to-real-FINAM` or
runtime-driven live micro be discussed.

## Stage 8A-0 / Stage 8A-1 closure history (2026-08-15)

- Transition Gate 7→8 R3 was independently accepted at
  `630bef3fb9aa07bbc377498fc052f085155a043c`.
- Stage 8A-0 refreshes the current public FINAM PLACE/CANCEL, enum/status and
  instrument prerequisite contracts and reports `MATCH` against the existing
  builder, classifier and registry sources.
- The slice is docs/evidence/checkers only. No production Rust, Cargo or CI
  workflow files change.
- The Stage 8A-0 R1 scanner and exact 41-case negative harness passed and its
  immutable handoff was independently accepted at `c949d7f`.
- FINAM POST/DELETE, broker dispatch, runtime-live and real orders remain
  closed.

Stage 8A-0 R0 at `104cdf8f1ff0a645a5681eae653962ba59016123` was not
independently accepted due to regression-runner and handoff-evidence gaps. The
R1 candidate restores all-target serialized workspace/doc tests, packages and
SHA-binds every gate log, records the inherited Redis timing witness and raises
the mandatory matrix/negative count to 41/41. FINAM contract snapshot/parity
remain unchanged at `MATCH`; that external acceptance opened only Stage 8A-1.

Stage 8A-0 R1 was independently accepted and closed at `c949d7f` on
2026-08-15. Stage 8A-1 R0 at `29b8686` was not accepted because its opaque
capability could still be minted from caller-constructible proof data. The
Stage 8A-1 R1 at `ef6b9ac` was not accepted because its seal bridge was cached,
accepted-only and its non-durable proofs lacked production issuers. R2 at
`1664236` closed dispatch-ready/current-seal authority but was not accepted
because its caller-selected root, free-form arm nonce and PLACE-only
continuation remained forgeable or asymmetric. The accepted R3 implementation adds
an owner-mediated identity-pinned authority root with external config anchor,
opaque trusted current sources, one arm per durable request and symmetric
PLACE/CANCEL revalidation. The 76-row matrix and exact 70-case negative harness
are mandatory. R3 was independently accepted at `1ff0415`; it opened only
Stage 8A-2 request-builder composition behind a strict no-send boundary. HTTP,
Redis live consumer, broker dispatch, runtime-live and real strategy orders
remain closed.

Stage 8A-2 R1 was independently accepted and closed at
`16180ac4f8eab761b3b055c1f5515f62cd94bfb9`. Stage 8A-3 R1 at `aeef1bd` was
not accepted due to venue-symbol binding, historical-classifier alias closure
and current-stage governance findings. Stage 8A-3 R2 is the active corrective
candidate with independent acceptance pending. It remains an endpoint-specific,
local-observation FINAM PLACE/CANCEL classifier with no network send. The
2026-08-15 official REST refresh exactly matches the accepted Stage 8A-0
PLACE/CANCEL document hashes. Historical M3d2 classification is not Stage 8
authority. Stage 8A-4+, transport, Redis live consumption, broker dispatch,
runtime-live and real orders remain closed.

Stage 8A-3 R2 was independently accepted and closed at
`012c9bfa51c1d6206fbd9a7e1f06f1fc90fdf30d`; its final review SHA-256 is
`2e969db40bd847230f4df426ce3ee235f2f2273b87a778297b4588bf1f127232`.
Stage 8A-4 Design R2 was independently accepted and closed at
`cc58c10d22db312cd83640f1c1e7fd86861a4594`; its final review SHA-256 is
`43315b4653482998f0d112adbdcfc857afde8d1b68de94b3663b929c1ebad99e`.
Implementation R1 at `245fea18f3f22bd4233eed4f9207445efd0a6d46`
was not accepted due to four pure-reducer P1 findings. Implementation R2 at
`3c445aef6dce3f38a81ee477eaa73e56ffdc0a80` closed those findings but was not
accepted due to three narrow P1 findings. Implementation R3 at
`5a846f9852c7fe58b9a24891c22e9d9dafeefd27` closed those findings but widened
trade support beyond Design R2. Implementation R4 was independently accepted
and closed at
`4caf07c16ddad021add7cffe6e887165e49e1bf0`; its final review SHA-256 is
`0f8de37819ccc005bbc609bc21f029f5783ccdd43c0a634b4c09614f507c2a0a`.
Durable-composition Design R1 at
`80fe35ef67e335540e0984781f63a99af794bfe1` was not accepted because it left
post-append seal, stable replay identity, post-effect controls and hold
settlement ambiguous. Durable-composition Design R2 was independently accepted
and closed at `6ddf54ef9d7f740dc59cd2450e78301be3d068cb`; its final review
SHA-256 is `160b674d661982b6dbaa6248c2c4acaf883543cb8be99318ef04b0787492f4ba`.
Implementation specification R1 at
`e3d0ac39dcff25439a7e78f51142b852d8347a2f` was not accepted because the full
V2 causal envelope, partial mixed-batch replay, complete-record suffix binding
and optional-ID compatibility projection were not fully frozen. The active
slice is corrected Stage 8A-4 durable-composition implementation specification
R2. It closes those specification gaps while retaining additive V2 and immutable
V1. Acceptance may open only I1 canonical codec and mixed replay, with no
writer. No production durable apply or execution surface is open.
Durable apply/journal,
ACK/readiness publication,
`ProvenNoMatch`, retry/resend, FINAM POST/DELETE, Redis live consumption, broker
dispatch, runtime-live, real orders, Stage 8A-5 and Stage 8B remain closed.
## Stage 8B-P1-e R9 boundary/regression correction candidate (2026-09-09)

R8 `fcac93e47e6dbb2f5c96c0fa28ce1c99cd603b3e` is HOLD after independent
review. P1-e R9 is the active narrow design/checker candidate. It distinguishes
route-bound Redis reattachment checkpoints from new durable seals, limits E05
to normal-loop pre-shutdown S_ack, binds 30 route cells to 46 exact branch
fixtures, composes both pending and AlreadyAcknowledged due-timer paths, and
defines a reusable current-source I0 regression entrypoint without weakening
or modifying the historical P1-d4 gate. Production Rust is unchanged. I0,
supervisor, installation, operational DB0/VPS, FINAM POST/DELETE, broker
dispatch, runtime-live and real orders remain closed pending independent R9
acceptance.

## Stage 8B-P1-e R10 outcome/source and I0 evidence correction (2026-09-09)

R9 `4051a7b4d2c810100aaf983bddede62dbd03d96f` is HOLD after independent
review. P1-e R10 is the active narrow design/checker candidate. It keeps all
accepted R9 route, shutdown and timer semantics, replaces the ambiguous durable
counter with source-derived `replacement_seal_commit_total`, corrects FX10 and
the LR12/LR15 composite fixture totals, and binds those totals to unchanged
accepted Redis/recovery source. The future I0 gate now requires one clean
immutable tested commit, mandatory retained PASS/FAIL evidence outside the
repository, and six fully qualified exact tests with one-selected/one-passed
enforcement. Production Rust is unchanged. I0, supervisor, installation,
operational DB0/VPS, FINAM POST/DELETE, broker dispatch, runtime-live and real
orders remain closed pending independent R10 acceptance.

## Stage 8B-P1-e I1A closure and I1 first-boot checkpoint (2026-09-13)

The I1A source correction at
`8360c4701b6abbe75ced988cf8dd2d74487e1846` is independently accepted. It
closes exact five-field M10 effect binding and V4-prefixed journal-ahead
recovery without opening deployable I1 or operational activation.

The initial I1 F00-F17 first-boot checkpoint at `21fda88` received HOLD for an
unbound candidate semantic ID, date-count-only History completeness and missing
F00 filesystem tests. The correction at `4d7ee64` received `SOURCE ACCEPT` on
2026-09-13: P1-FB01, P1-FB02 and P2-FB03 are closed. Active source-plan v2 now
binds wire schema/domain v2, while the design-pinned v1 facade and fixed-path
names remain compatibility names and the v1 wire artifacts remain historical
review evidence only. The separate governance closure is the current review
candidate; complete deployable I1 is not yet accepted. The first closure at
`3d43c89` received HOLD solely because its mutation harness could count a
missing-Git infrastructure error as a semantic rejection. The active narrow
correction requires a same-path positive fixture, rejects no-op mutations,
classifies missing Git authority as infrastructure and matches every semantic
mutation to its expected failure category. It does not change accepted
Rust/Cargo source semantics.

The corrected boundary authenticates a fixed observation-only source,
reconstructs the fixed Hybrid IMOEXF profile, admits fresh flat Stage 4 truth,
warms canonical History M10, independently rebuilds and validates High180
riskgate state, proves empty pending streams, processes one zero-intent Replay
candidate and feeds the accepted Stage 5G export/restore plus Stage 8B-P1
durable-root transaction. Its full fixture contains 10,648 M10 bars across 121
sessions and 120 non-zero High180 outcomes. The integration test proves one
identity-derived durable directory and restart without a second first boot.

This checkpoint is not complete I1. Transaction V5/receipt/provenance,
deployable owner loop, signal/panic/exit handling, the complete route/restart
process matrix, systemd/install material and aggregate I1 acceptance remain to
be implemented separately. Operational Redis DB0/DB15, VPS activation, FINAM
POST/DELETE, broker dispatch, runtime-live and real orders remain closed.

## Stage 8B-P1-e I1 transaction V5 classifier correction (2026-09-14)

The first-boot governance correction at
`21eaf01916f2da5eaacb191b4d7339a8101070ad` is independently accepted and is
the immutable predecessor of this source line. Transaction source `fdab06a`
is HOLD due to P1-TX01: its quarantine classification compared the marker only
with the absent active-root identity. The active correction chooses exactly
one active/quarantine layout before identity validation and adds executable
positive and negative quarantine filesystem fixtures. The source line implements
transaction V5, authenticated receipt V2 and exact first-boot provenance in a
Stage 6 restart package V2. Ten filesystem crash hooks have deterministic
classifications; the four post-seal response-loss frontiers can resume to the
same adopted authority. Stage 6 advance and Stage 5G replacement preserve the
V2 provenance instead of silently resealing as V1.

This remains a source-review candidate, not complete deployable I1. Pre-seal
administrative recovery, the owner loop and the process signal/panic/restart
matrix are subsequent review slices. Operational Redis DB0/DB15, VPS
activation, operational credentials, FINAM POST/DELETE, broker dispatch,
runtime-live and real orders remain closed.

## Stage 8B-P1-e I1 pre-seal administrative recovery candidate (2026-09-14)

The transaction V5 classifier correction at
`5e2e157e032406fdbb9047c33c641f5973514504` is independently accepted and
P1-TX01 is closed. The current child source slice implements the seven exact
pre-seal administrative selectors. It binds each one-shot selector to the
validated deployment, source-derived transaction ID and fixed recovery
confirmation, then repeats a fresh authenticated V5 classification before any
mutation.

Prepared and all three pre-adoption marker-temp frontiers continue the same
transaction to receipt V2 plus Adopted. The JournalDurable response-loss path
opens only the already-existing empty journal under the Stage 7 writer lease;
it cannot create a second journal. Incomplete RootPublished/JournalDurable
roots are retained through no-replace quarantine and marker finalization with
directory fsyncs. Authenticated quarantine history now rejects reuse of an old
bootstrap-attempt generation. Focused filesystem tests cover selector mismatch,
all continuable frontiers, both quarantine frontiers and response loss after
each administrative rename family.

This is still not complete deployable I1. The owner loop, installed
`bootstrap-recover` composition and release subprocess signal/panic/restart
matrix remain next review slices. Operational Redis DB0/DB15, VPS activation,
operational credentials, FINAM POST/DELETE, broker dispatch, runtime-live and
real orders remain closed.

## Stage 8B-P1-e I1 pre-seal recovery freshness correction (2026-09-14)

Independent review placed `be6707391dc53327fa3a29a40836d24f71eca850` on
HOLD for `P1-PSR01`: every recovery action incorrectly depended on repeating
the 300-second fresh broker-truth admission. The current correction candidate
keeps that freshness rule unchanged for a new first boot and separates
existing-transaction recovery authority.

Remove-marker-temp, quarantine-root and finalize-quarantine now use only the
exact selector, validated deployment/runtime identity, HMAC-authenticated
durable marker with recomputed transaction identity, and fresh V5 filesystem
classification. Continuation first authenticates the marker, then permits
historical reconstruction only from the byte-exact original F00 bundle and
all marker-bound provenance hashes. Missing or changed historical bytes fail
before mutation while safe quarantine remains available.

Time-advance tests cover the 300/301-second boundary, 30-day administrative
recovery, historical continuation at 301 seconds and 30 days, and changed
bundle rejection without filesystem mutation. This remains a correction
candidate requiring independent acceptance before the owner loop opens.
Operational Redis DB0/DB15, VPS activation, FINAM POST/DELETE, broker dispatch,
runtime-live and real orders remain closed.

## Stage 8B-P1-e I1 committed Initial-LIMIT restart checkpoint (2026-09-17)

The local fresh signed Initial-LIMIT checkpoint at `89c243d` precedes this
narrow accumulated source slice; neither `89c243d` nor `3290371` has separate
independent acceptance. The candidate composes the previously deferred
`ScheduleBindingCommitted` startup route without reopening schedule-source or
strategy-callback authority.

Initial-LIMIT V4 now retains the exact command-publication recovery-seal
generation and commitment. Fresh commit, journal-ahead recovery and ordinary
restart validate that binding against the durable predecessor. The Redis
restart path then reclaims the exact predecessor M10, atomically revalidates
the immutable publication marker and command bytes, verifies the exact first
successor, and enters the inherited P1-d3 lifecycle at `S_ack`. It preserves
the signed schedule high-water and reaches `S_truth`, source XACK-last and
exact `Ready` without a second schedule read, Hybrid callback or command
publication.

A real-Redis plus disk-restart test proves one pending source before restart,
zero schedule reads after restart, unchanged command-stream length and zero
pending sources only after the replacement truth is durable. At that
checkpoint, generated Market, Cancel, Day-expiry and later retained
Initial-LIMIT startup frontiers remained subsequent slices. Operational Redis DB0/DB15, VPS activation, FINAM
POST/DELETE, broker dispatch, runtime-live and real orders remain closed.

## Stage 8B-P1-e I1 generated-Market process correction candidate (2026-09-17)

Independent review placed generated-Market process checkpoint `66591fd` on
HOLD with `P1-GMP01`, `P1-GMP02` and tooling finding `P2-GMP03`. The
independently accepted I1 baseline therefore remains
`a655da96ace23eb61d89642f63c49e5275ff98bd`; `89c243d`, `3290371` and
`66591fd` are accumulated local implementation checkpoints rather than
accepted predecessor boundaries.

The active narrow correction composes the generated-Market
`CommandPublished` route with the accepted signed-schedule C-F sequence while
preserving the P1-d4 reservation, publication marker and package identity.
Prepublication is now classified from authenticated durable state before the
linear owner is consumed, so generated Market reaches only its
reservation-bearing publisher and the generic-path prohibition remains
intact.

Fresh execution writes and rereads one V4 record that binds the exact
predecessor M10, first canonical successor, request/command identity and
prepublication recovery seal before the existing generated-Market paper
provider can execute. The P1-d4 replacement-seal rules accept the additional
generation only when the checkpoint-covered V4 proves that exact publication
binding; the legacy no-V4 generation contract remains unchanged.

Authenticated restart directly from the committed V4 reclaims the exact PEL
entry, revalidates the immutable Redis marker, canonical envelope, command
bytes, reservation and publication binding, verifies the same first successor
and restores signed-schedule high-water. It performs no schedule reread or
command republish and rejoins the existing combined
`S_ack -> S_truth -> XACK-last` path. A real-Redis plus disk-restart test proves
the command-stream length remains unchanged and the source stays pending until
truth is durable.

When the exact successor M10 has not arrived, plain Market, generated Market
and Initial-LIMIT retain one typed published owner instead of returning a
terminal missing-entry error. Every bounded retry rereads the current signed
schedule; predecessor loss, gap, payload mismatch and identity mismatch remain
fail closed. The I1A source harness now validates the explicit
Initial/Working/Cancel route partition and executes positive/no-op controls
before 102 mutations.

Cancel, Day-expiry and their retained dispatch schedule routes remain later
I1 slices after independent acceptance of this correction. Production `run`
wiring and process signal/panic/SIGKILL evidence are also separate later
boundaries. Operational Redis DB0/DB15, VPS activation, FINAM POST/DELETE,
broker dispatch, runtime-live and real orders remain closed.

## Stage 8B-P1-e I1 process supervision review correction (2026-09-23)

Independent review placed process checkpoint `95f733d` on HOLD for two narrow
evidence defects. The implementation path itself remains unchanged; this
candidate repairs the OS-process witnesses without opening any operational
surface.

The Redis in-flight witness now runs the single production startup future
through a byte-transparent RESP proxy. The proxy records only a response that
the isolated Redis server has already processed, then withholds that exact
`GET` or `XPENDING` reply while SIGTERM/SIGINT exercises the real production
`tokio::select!`. Durable bytes, Redis DUMP/PTTL state, the empty PEL and
ordinary re-admission are compared after exit 0. The exit-72 contract is proven
separately with a genuinely noncooperative owner under the common supervisor;
it is no longer presented as a Redis transport result.

The V5 positive witness no longer injects an intent or resets Redis. Fresh
flat paper V5 continuously executes decision/successor M10, the Hybrid
callback, Market publication, paper outcome, replacement truth and XACK-last.
Direct effect counters plus durable journal and Redis inventories prove no
repeat across restart and exact already-acknowledged continuation. Cancel is
documented and tested through its actual process ingress: an authenticated
durable restart outcome. The synthetic LIMIT/Cancel helper remains only as an
explicit isolated fixture.

The correction gate retains command logs for the inherited process matrix,
the two repaired witnesses, source/negative checks, strict clippy and the
existing transaction/restart contracts. Operational Redis DB0/DB15, VPS
activation, FINAM POST/DELETE, broker dispatch, runtime-live and real orders
remain closed pending independent acceptance.

## Stage 8B-P1-e I1 process signed-authority correction (2026-09-23)

Review of `e7ae487` closed P1-PS02 and narrowed the remaining process finding
to P1-PS05: the continuous V5 Market witness still used a fixture authority
with no V4 proof. The active correction preserves the same V5 durable root and
Redis namespace but routes the real callback and published Market command
through a fixture-signed envelope, the production schedule reader and an exact
V4 binding before any provider effect.

The new pre-effect restart reconstructs only
`P1eScheduleBindingCommitted`. Its continuation reclaims the exact source PEL,
revalidates the immutable command marker and first successor, passes latches E
and F, then commits paper ACK/truth and XACK-last. Fresh execution records one
schedule read; committed recovery records zero. The post-truth restart reaches
the exact P1-d2 truth frontier and resolves as `AlreadyAcknowledged` without a
second callback, publication, provider effect, schedule read or XACK. Initial
adoption marker/receipt bytes remain unchanged.

The process source checker and mutation harness pin the signed read, V4
commit/restart, marker revalidation and no-legacy-authority properties. P1-PS02
and the accepted Cancel ingress evidence are not reopened. Operational Redis,
VPS activation, paper-provider activation, FINAM POST/DELETE/send, broker
dispatch, runtime-live and real orders remain closed pending independent source
acceptance and later aggregate I1 review.

The immutable packaging run also exposed a pre-existing wall-clock cliff in
two inherited Stage 5D source-owned restart tests: their test-only persisted
timestamp became older than the current riskgate session after 2026-09-21.
Their fixture now uses the already accepted chronology ceiling. This changes
no production path and keeps the full-core regression run deterministic.

## Stage 8B-P1-e I1 aggregate closure readiness package (2026-09-23)

Process supervision source at
`1086b8d95e10514532d1c25c57956eca943b732c` is independently SOURCE
ACCEPTED; P1-PS02 and P1-PS05 are closed. The continuous V5 Market witness is
now described precisely as a controlled restart at the durable V4 pre-effect
frontier. Its four observations are initial adoption, committed V4 before
effect, post-truth/XACK and repeat admission after `AlreadyAcknowledged`; it is
not an OS-SIGKILL witness for plain-Market V4 or a claim about every project
crash frontier.

The aggregate readiness package reconciles fourteen accepted I0/I1 milestones
and their independent-review hashes. I1 remains open. Telemetry DTOs,
readiness classification and Redis `NOMKSTREAM` write primitives exist, but
production telemetry composition is not wired. A P1-e-specific fixed-path
install transaction, systemd unit/material and target-Linux installation
evidence also do not yet exist.

The proposed remaining order is: telemetry composition source, fixed-path
installation/systemd material, then one immutable aggregate I1 acceptance
package. Operational Redis DB0/DB15, VPS installation/service start,
paper-provider activation, FINAM POST/DELETE/send, broker dispatch,
runtime-live, real orders and P1-f remain closed.

## Stage 8B-P1-e I1 telemetry composition candidate (2026-09-24)

The production process now composes the accepted health/readiness contract
after authenticated durable admission, verify-only Redis attachment, S06
acquisition and schedule-reader attachment. A restricted write-only publisher
cannot read/claim/XACK source work or publish commands. The bounded telemetry
task emits immediate, distinct-transition and periodic snapshots with exact
`NOMKSTREAM MAXLEN = 4096`, first-wins fail-closed shutdown and exit class 71.

Isolated Redis evidence covers all five phases, periodic publication,
missing-stream no-create, backpressure, redaction and closed live flags. A real
child production process reaches `PaperReady`, receives SIGTERM, publishes
`Draining` and `Stopped`, exits zero, preserves durable bytes and leaves the
M10 PEL empty. At that immutable commit this was a source review candidate, not acceptance.
The subsequent correction was accepted at `b6f6d5b`; the
historical candidate paragraph is retained for lineage. Operational Redis,
VPS activation, paper-provider activation, FINAM send, broker dispatch,
runtime-live, real orders and P1-f remain closed.

## Stage 8B-P1-e I1 telemetry correction candidate (2026-09-24)

The correction series above `22ad2d546ba358e8c42d28ce0c3d8bb3a275535a`
is anchored to the accepted aggregate-readiness baseline
`896ad1b2f85ea47a59212001eb713befaea26832`. Independent review closed
P1-TEL01 and P1-TEL02 at the partial correction
`a38d8c6c539a47f3f0e82965d40960d239114815`; this narrow follow-up addresses
only the remaining P2-TEL03 without opening installation or operational
surfaces. The common supervisor now wakes
on a telemetry-retained shutdown intent without an OS signal, actively observes
early telemetry-task completion, preserves one first-wins deadline through
owner drain and final publication, and maps telemetry completion before that
deadline to 71 versus deadline expiry to 72. Armed child telemetry tasks are
aborted on parent exit or unwind.

Every publication reconciles the current latch and a time-bounded source-poll
freshness observation. A queued Ready transition cannot restore PaperReady
after shutdown, and an in-flight production Redis poll has an executable
witness showing Draining heartbeats before the response is released and no
later PaperReady. A separate witness proves freshness expiry while the
telemetry writer remains live.

Read-only diagnostic bridges obtain semantic/ACK timestamps and exact seal
generation/commitment from the authenticated runtime/recovery owner. Typed
stopped/retained/committed boundaries capture the final diagnostic snapshot
before consuming their owner. The production lifecycle drain emits ACK and
truth observations, exact Ready emits the post-XACK observation, and terminal
paths reread actual PEL. The bounded production publisher test compares Redis
payloads against those real hooks without manually driving reporter
transitions. Blocked recovery emits one contract-domain-redacted hash per
canonical request ID rather than a semantic-batch hash.

Getter/serialization evidence, retained component evidence and production
composition evidence are tracked separately; only the last supports claims
about published ACK/truth/XACK payloads. At `a38d8c6` this remained a source correction review candidate, not acceptance; the correction was subsequently
accepted at `b6f6d5b`. Fixed-path installation/systemd material is therefore
the active candidate below. Operational Redis, VPS activation, paper-provider
activation, FINAM send, broker dispatch, runtime-live, real orders and P1-f
remain closed.

## Stage 8B-P1-e I1 fixed-path installation candidate (2026-09-24)

The accepted deployment-identity V2 is now materialized under
`deploy/stage8b-p1e/`. The ordinary unit invokes only fixed-path `run`, permits
only Unix plus IPv4/IPv6 loopback, pins Redis egress to loopback addresses and
retains the accepted 600-second restart window and 100-second stop boundary.
The bootstrap and recovery units are AF_UNIX-only private-network oneshots.
All three use the same persistent `moex-p1-paper` identity, fixed systemd
credential and exact read-only/config plus writable-state custody.

The installer accepts only an explicit root and binary, installs public package
material transactionally, runs sysusers/tmpfiles and static systemd
verification, and records that no activation occurred. Operator config,
first-boot source and lifecycle credential are deliberately not installer
inputs. Exact reinstall is idempotent. Rollback refuses both operator material
and any durable-state evidence, removes no secret/state and leaves persistent
identity/directories intact. The static gate and 35-case source/evidence
mutation harness are green. The isolated Ubuntu 24.04/systemd 255 rehearsal
installed a release supervisor built from the accepted `b6f6d5b` source and is
also green for clean
install, parser verification, exact reinstall, both fail-closed rollback cases
and clean public-package rollback. It ran under a separate network namespace,
loaded/started no unit and contacted neither Redis nor FINAM.

This slice does not close aggregate I1. Operational installation, service
start, Redis DB15/DB0, VPS activation, paper-provider activation, FINAM send,
broker dispatch, runtime-live, real orders and P1-f remain closed.

Independent review placed `37b9d06` on SOURCE/MATERIAL HOLD with P1-INS01,
P1-INS02, P2-INS03 and P2-INS04. The active correction is limited to fixed
manifest/deletion authority, protected path and service-account custody,
empty-quarantine rollback semantics, a real CLI filesystem matrix and a
self-contained evidence runner. Accepted units and Rust telemetry/process
semantics are unchanged. Aggregate I1 and every operational/live surface stay
closed pending a new immutable source/material acceptance.

## GOV-CI detached Stage 8A-5 temporal replay repair (2026-09-27)

The accepted source/governance PR at `8f771d7` exposed a historical detached
Stage 7B fixture whose fixed persisted timestamp expired on 2026-09-21. The
active repair is governance-only: the immutable Stage 8A-5 gate remains exact,
and a SHA-bound cargo wrapper applies the already accepted `e7ae487` test-only
chronology normalization solely inside the 10 exact cargo-test checkouts in the
executed inherited Stage 6/7/8A-5 graph that share the accepted source pre-image.
Current production Rust/Cargo bytes and all closed operational/live surfaces
remain unchanged. This repair requires a narrow independent review before the
PR head is advanced and merged.
