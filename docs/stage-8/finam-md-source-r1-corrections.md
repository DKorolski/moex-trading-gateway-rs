# FINAM MD source R1 — corrections to 754923a3

26.11.2026. Review input: FINAM_MD_GATEWAY_754923a393ac_SOURCE_REVIEW_R0_RU.md.
Reviewed candidate: 754923a393ac5185aa8841e545b83eb4a4d88a9c, CHANGES REQUESTED.
Accepted baseline remains dc215abcf57b119d7b58a0495b0ba561b25feac2.
R1 requests review; it is not acceptance, Linux release or an operational permit.

## MD-R0-1: current M1 at commit

After HTTP, reread known M1 and compare against the candidate. One Lua boundary
then compares exact source range IDs/hashes/payload bytes before M10 append.
Changed inventory yields INVENTORY_CHANGED/re-evaluation; omitted known M1 is
affected-lane HOLD. REST never locks the M1 pump. Exact duplicate recovery retains
the original immutable Slot, even when later observations appear after its cutoff.

Tests: m10_http_barrier_detects_m1_arriving_during_rest (real loopback HTTP barrier,
second Redis connection inserts M1; independent peer progresses; no false empty/EOD)
and m10_atomic_inventory_cas_prevents_contradictory_commit (change after the final
checked inventory; CAS refuses append; unchanged positive/dedup).

## MD-R0-2: verified prefix before extension

First open/reopen or ambiguous append atomically reads current-Plan prefix,
global tail and checkpoint. Check contiguous labels/IDs, every Slot/proof and
a chain over exact retained bytes, then cache the verified frontier. Errors
invalidate the cache. Ordinary idle ticks do not rescan that prefix.

One new metadata key, :m10-frontier, records Plan hash/count/tail/prefix chain.
It advances in the SAME guarded Lua call. Missing middle rows, changed metadata
with unchanged values hash, and erased prefix with surviving checkpoint HOLD
before extension. There is no repair/trim/backfill behind an invalid frontier.
This is a local integrity checkpoint, not broker-signed provenance or a new service.

Lua has isolation, not general rollback. Checkpoint intent precedes final XADD;
if append fails, no uncheckpointed Slot is exposed and the incomplete intent HOLDs.
Tests: m10_reopen_checks_interior_and_checkpoint_before_extension and
m10_script_write_failure_never_exposes_uncheckpointed_slot (disposable Redis ACL).
Existing positive SIGKILL/restore remains unchanged.

Total namespace/Plan/checkpoint loss, adversarial live-cache mutation, power loss
and all server IO frontiers are NOT qualified. Do not infer fresh authorization
or continuity after such loss. R0 MD data is unaccepted and not auto-migrated.

## MD-R0-3: calendar membership per M1

Retain normalized original windows. Every M1 needs positive Trading/Auction
intersection; touching is not overlap. Check construction, readers, restore and
EOD. Do not silently filter unexpected Closed/Clearing rows, require ten M1, or
shift nominal boundaries. Test each_m1_requires_positive_calendar_intersection_for_rest_ws_and_eod
covers REST/WS, clearing/touching negatives, a30-second auction positive and invalid EOD.

## P2: command deadline, EOD scope and clocks

- Recovery600s bounds unresolved finite recovery commands AFTER failure, including
  pending connect/resync and M10 steps; progress updates the shared deadline.
  Backoff is capped AFTER jitter at30s/remaining budget. Completed handshake,
  SUBSCRIBE-send and resync enter TRANSPORT_OBSERVING, not READY. Healthy quiet
  transport may remain there without a DATA timer;60s physical stability may
  reset recovery. DATA binding is still required for source READY, neither grants
  model readiness. Overall run/STOP are separate bounds. Paused-time tests cover
  pending work, quiet observation and progress racing an old deadline.
- Refreshed same-day label OR allowed-M1 changes after EOD emit EOD_INVENTORY_CONFLICT
  and HOLD projection, without rewriting EOD. EOD v2 explicitly scopes credit to
  retained_plan_inventory_only; logs say full_day_attested=false. A valid short
  Schedule fragment alone does not earn whole-day operational credit. Demonstrate
  complete intended-day scope separately before real EOD acceptance.
- M1 v2 renames pre-append time to candidate_at_ms. Separate confirmed_at_ms is
  captured only after successful append/dedup AND exact readback; no receipt is
  returned on lost reply. Candidate clocks are never retimed. M10 Slot is v2.
  Future model freshness needs actual consumer receipt too; no2s SLA is claimed.

First deployment requires reviewed NEW isolated namespace/instance, not DB number
alone: root-pinned config/account, single-writer ownership, real persistence,
credentials and bounded systemd STOP qualification. No implicit R0 migration.

## Evidence and next step

scripts/test_finam_md_gateway_local.py retains all old9 integration parents and
adds5 targeted parents; two child helpers are not gates. Shared broker/model/CI
code is unchanged by R1. All HTTP/WS inputs are fixtures; Redis is temporary local.
No real credential, FINAM request, VPS, P0/DB0 or order action.

One narrow source R1 review against 754923a3, then exact Linux build and isolated
native Redis/credentials/STOP qualification. Real combined MD smoke/soak requires
separate operational permission. No history re-audit or new architecture cycle.
