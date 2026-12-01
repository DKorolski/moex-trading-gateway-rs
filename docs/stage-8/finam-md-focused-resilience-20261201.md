# FINAM MD — focused resilience correction after overnight R1

Source-review candidate only. Original run `md-gateway-overnight-20261130-r1`
remains `HOLD_OR_PARTIAL`; the exact original RI and terminal M10 failure
causes remain `ROOT_CAUSE_UNPROVEN`. No deployment or new observation is
authorized by this source change.

Baseline: Rust `bb6ccc96690e09d50897a2a55ccd4b36feaece3d`, implementation
parent `832daf5dd69b218324915aee9c9503c70625d929`. The Rust/Cargo trees of
those two commits are identical. Independent incident review of 1 December
accepted the retained evidence and requested this focused correction.

## Candidate convergence, not stored-data leniency

M10 preparation reads an exact, validated M1 inventory before constructing an
unpublished candidate and again afterwards. An append-only inventory change
discards the attempt; loss or replacement of an already witnessed exact token
is fatal. Every retry reconstructs the candidate; it never patches an old slot.

WS eligibility checks the complete coverage/generation/provenance requirements
for every included row before constructing a strict Slot. Stale coverage or mixed
connection generations select the existing admitted REST path. A WS candidate is
also rechecked against the latest coverage after the inventory reread. Terminal
M10 remains REST-only.

An admitted REST candidate missing an already-known valid M1 is
`CandidateInputsChanged` only at the preparation boundary. Invalid known rows
remain fatal. Retained `Slot::validate`, `compare_known`, Plan/frontier/hash/
payload/ordering checks, Lua inventory CAS and exact readback are not weakened.
`CanonicalIntegrity` itself is still non-retryable.

The existing M10 Recovery budget is 600 seconds. Input divergence uses the
existing five-second retry delay and does not reset the deadline. STOP races
both the preparation future and retry sleep. No synthetic minutes, canonical
rewrite, schema changes or changed consumer behavior are introduced.

## Protocol diagnostics and narrow recovery

Every rejecting parser branch returns a typed stage/reason plus safe frame
kind/length and match flags. The pump emits these with the real connection
generation and the auth generation used for that socket/subscription. This is
not relabelled as the latest independently renewed REST auth generation.

No frame contents, subscription keys, auth tokens, provider error text or raw
error envelopes are logged. A mapper DTO failure is distinguished from a
Numeric/Range rejection even where the former still maps to Protocol.

Only the already-supported `EVENT CONNECTION_CLOSED` is a classified session
control outcome that initiates the existing reconnect/rebind/resync path. It now
has an explicit diagnostic. Unknown ERROR codes (including an unproven numeric
code 14), foreign binding/symbol, invalid data and strict parser failures remain
fail-closed. No new broker-code semantics are guessed. Binary/unsupported WS
messages are diagnosed but are not automatically retried.

Diagnostic output has fixed per-class per-instrument process-wide caps. It
does not change heartbeat, jitter, backoff, recovery ceiling or lifecycle
sequence numbering. Normal bounded diagnostics do not contain free-text data.
Each of candidate divergence, recoverable control and rejecting protocol has
its own 16-line cap. Successful recovery chatter cannot exhaust the rejection
budget. At the tested 1024-byte bound this adds at most 144 KiB across three
instruments/process, rather than one diagnostic for every received DATA frame.
Existing high-volume duplicate/data logging is not redesigned in this slice.

## Additive STOP reporting

The future source-template result adds `outcome_axes` for physical containment,
main exit outcome and recorded force/uncertainty. These are descriptive axes,
not replacement qualification predicates. The old `hard_deadline_proven`
expression, issue policy and safety path remain unchanged. Original result,
receipts and installation package have not been edited.

## Verification

Run:

```sh
python3 -B scripts/test_finam_md_gateway_local.py \
  --output /absolute/new/evidence-directory \
  --accepted-snapshot /absolute/path/redis-after-md-stop.json
python3 -B -m unittest discover \
  -s deploy/finam-md-gateway/20261128-overnight-soak-r0 -p 'test_*.py'
```

The first command creates and removes only its own disposable loopback Redis.
HTTP/WS fixtures are compiled exclusively under `cfg(test)`. It runs the real
Rust actor/preparation/store paths for:

- M1 arrival during REST and before Lua CAS, without false empty/EOD;
- stale/mixed-generation coverage and REST fallback;
- temporary missing-known convergence and persistent missing-known expiry at
  the unchanged 600-second deadline (Tokio virtual clock, not a live soak);
- unchanged fatal stored corruption and healthy peer-worker progress;
- allowed session control -> rebind/resync, unknown ERROR/binary -> no retry;
- STOP while REST is blocked and during convergence retry sleep;
- original R1 public snapshot decoded and validated by actual strict Rust code:
  2756 M1, 358 M10, 9 sessions including EOD rebuild.

The original snapshot is an explicit public evidence input, not a private
runtime input or an invented replacement for a missing rejected frame. Its hash
is pinned in the Rust compatibility test. No current-time retiming is applied.

Local gates also retain existing Redis corruption/reply-loss/restart/EOD tests,
strict clippy, broker-core/broker-finam regressions, format and safe log-view
tests. Evidence and exact counts are provided separately with the immutable
source commit and diff. Local test success is not Linux release/native/FINAM
acceptance.

R0 local evidence: 37 normal Rust tests; 22 explicitly executed integration/
compatibility gates; 413 broker-core and 105 broker-finam regressions; strict
clippy and format PASS. The source-template Python suite has 93 passing tests.
The integration count excludes the two fixture-helper subprocess entry points.

## R1 — RESILIENCE-R0-1 correction

R0 source review of `b580e9550afa5762a84953a7430c49d14d0b5b0b` accepted the
other scoped changes but found one P1: a retried candidate could forget an M1
that had disappeared or whose exact token had changed. This correction is local
to that finding; protocol, reporting, recovery and store CAS code are unchanged.

`PendingInventory` lives in the existing M10 task, outside the resettable Store
cache. It retains the slot/Plan identity and at most ten exact Redis tokens
(ID, values hash, payload). Both initial and post-candidate reads must extend the
previous tokens as an exact prefix. Only monotone append can remain transient.
Removal, replacement (even with the same valid values hash), backwards frontier
movement or changed unresolved Plan/slot identity returns CanonicalIntegrity.
Successful observations update the bound even if the candidate itself must be
retried, and CAS refusal never clears it.

The bound is released only after verified commit/readback, or after
`Store::next_index` proves advancement past the pending slot (covering an
ambiguous successful commit). Merely retrying, losing a reply, rebuilding the
Store connection or reading an empty current inventory does not reset it.
This is task-local memory, not restart-persistent evidence or a new Redis
subsystem. No stored formats, extra keys, synthetic rows or production ACL
changes are introduced.

New Rust/Redis regressions deliberately use a privileged disposable-fixture
connection to remove or replace rows. Production writer ACL still forbids those
operations. Tests cover:

- regression between initial read and REST completion;
- deletion/replacement after exact Lua CAS refusal, plus normal append recovery;
- deletion/replacement across the real M10 actor retry loop, with no empty M10;
- exact-byte replacement with unchanged values hash, ten-token memory bound,
  and release only on verified append/advance.

R1 repeats the existing peer, STOP, budget, strict corruption, EOD, snapshot
compatibility and protocol gates; it does not add a new operational campaign.
Final R1 local gates: 38 normal Rust tests, 25 explicit integration/compatibility
gates, strict clippy, format, 413 broker-core and 105 broker-finam regressions PASS.

After SOURCE ACCEPT: exact changed Linux ELF/release review, then a separately
approved targeted real MD-only observation. No automatic new 24-hour soak, no
permanent service activation, models, DB0 or order layer in this slice.
