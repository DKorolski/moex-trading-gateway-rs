# FINAM independent MD gateway — M1 and opt-in M10/session

Focused receipt/offline-binding source slice (03-Dec):
[scope, invariants and limitations](../../docs/stage-8/finam-md-m10-receipt-offline-binding-20261203.md).
`m10_receipts` is disabled by default. No working dataset, ACL or consumer activation.

Continuous schema2 (source review slice 02-Dec): see
[operations envelope](../../deploy/finam-md-gateway/continuous-v1/README_RU.md) and
[future consumer contract](../../docs/stage-8/finam-md-continuous-consumer-contract-20261202.md).
Legacy schema1 remains bounded. No operational consumer or deployment is enabled
by this source change; all existing strict canonical/recovery rules remain.

Separate bounded executable, with no dependency on `finam-signal-shadow`,
`finam-shadow-models` or strategy-runtime. Uses existing `broker-finam` HTTP,
Decimal WS mapping, fixed catalog identities and admitted closed-M1 recovery.
Models/numerical code are unchanged. The fixed-origin GET client adds a typed
completed Schedule GET with a64KiB limit; old GET routes remain unchanged.

This is a development slice, **not operational acceptance or a deployment**.
M1/M10/session are implemented but not operationally accepted. Linux release,
real FINAM soak, model attachment and full crash/latency qualification remain.

## Entry and safety

`finam-md-gateway check-config /absolute/private-config.json` is file-only.
`finam-md-gateway run /absolute/private-config.json` explicitly starts network IO.
Both config and secret are private, owner UID, mode0600 with protected ancestors;
there is no dotenv lookup or account selection from the returned account list.
Redis is loopback, DB1–15 only, namespace `finam_md_v1:<run_id>:<symbol>:m1`.
No DB0, trimming, key deletion, consumer/model or order dispatcher exists.

Required config, with private values supplied locally (never commit them):

```json
{
  "schema_version": 1,
  "run_id": "md-m1-smoke-r0",
  "account_id": "EXACT_SELECTED_PRIVATE_ACCOUNT",
  "secret_file": "/run/finam-md-gateway/readonly-secret",
  "redis_url": "redis://127.0.0.1:6379/15",
  "instruments": ["imoexf", "usdrubf", "riz6"],
  "run_for_seconds": 900,
  "bootstrap_minutes": 30,
  "m10": true
}
```

This is not an authorized operational Redis choice. Deployment must select an
isolated instance/namespace and check its persistence; never copy the example
onto an existing P0 data stream. RIZ6 is explicit, with no automatic rollover.

## Behaviour

M10 is opt-in (omitted=false); it adds :m10 and :sessions streams, never models.
See [M10/session contract](../../docs/stage-8/finam-md-m10-session-eod.md).
R1 adds :m10-frontier metadata and a guarded current-M1 inventory commit.
See [R1 corrections and schema notes](../../docs/stage-8/finam-md-source-r1-corrections.md).

Each instrument owns its WS connection and Redis cursor. Auth is shared,
single-flight, checked against actual provider expires_at, readonly, selected
account and zero-delay RTSX permission. Renewal begins with a120s margin;
it does not tear down an established BARS subscription. A new command cannot
reuse an expired or cancelled cached grant. Security/account drift is terminal;
known unavailability is bounded retry, never an alternative account/token.
If renewal remains unavailable, the existing subscription cannot keep publishing
beyond the last verified actual expiry: the publication loop checks an atomic
deadline without waiting for the renewal HTTP mutex. No fictitious extension.

Handshake completion -> SUBSCRIBE send -> first valid BARS DATA binds the
subscription key. These are distinct observations, not a fabricated explicit
provider ACK. Missing proto3 snapshot bool means false; explicit snapshots are
context/recovery, never fresh live evidence. Identity/key/type/Decimal/timestamp
checks reject malformed input. No QUOTES dependency.

The WS pump/heartbeat is independent of REST and Redis waits. It answers ping,
sends its own ping every15s and checks the matching pong within5s. Quiet BARS
are not by themselves a disconnected transport. Initial no-DATA is not READY.

Redis checkpoint is reread on every connection. Resync queries15-minute chunks
from the retained cursor with2-minute overlap (or the explicitly configured
initial lookback). It reuses the fixed-origin bounded-body GET-only client and
`AdmittedClosedM1Snapshot::admit_for`: real completeness/length/hash/range checks,
not `bars.len()==10`, a manufactured receipt or a new history implementation.
The independent pump queues frames during REST; queue overflow triggers recovery.
A mandatory recovery snapshot cannot omit an already retained M1 in that range.
Known absence is integrity, not Timeout; price revisions remain diagnostics.

M1 observations finalize after close+1s from actual buffered data. Original
network receipt, finalization and candidate creation are distinct retained times.
The separate confirmed_at_ms receipt/log is post-append/readback, not a consumer
receipt or a measured delivery SLA. R1 uses M1/M10/EOD v2; no implicit R0 migration.
An original forming receipt is **not moved** beyond candle close. This is an
as-observed publication cutoff, not proof of no later provider revision.

Exact Redis IDs use M1 open milliseconds, with atomic append/dedup + readback.
Equal redelivery preserves original record bytes/times, including after a lost
caller receipt. Different values or previously unknown historical rows behind
the frontier emit REVISION_OBSERVED and do not rewrite canonical history or
promote a late revision to Live. They are diagnostics, not a completeness pass.
Changed/corrupt stored records fail the affected lane. A different healthy
instrument may proceed; shared account/security failure stops the group.

Retry backoff1/2/4/8/16/30s +/-20%; no lifetime three-reconnect limit.
After failure,600s bounds unresolved finite recovery commands, not DATA silence.
It resets on canonical progress OR60s uninterrupted handshake/SUBSCRIBE-send/
resynced physical observation with heartbeat. TRANSPORT_OBSERVING is NOT READY:
DATA binding is still required. Backoff is capped AFTER jitter at30s/remaining
budget. The overall bounded run and STOP remain separate from recovery.

## Logs

Every transition is one compact `finam.md.lifecycle.v1` JSONL line: source,
PID, sequence, connection generation, real UTC/monotonic times, typed event and
allowlisted counters/cursors. No raw token, account, key, provider message or
error Display/Debug. P0 unit/logs are unchanged.

Typical event inventory (actual interleaving is recorded, not forced):

`START`, `REDIS_CONNECTED`, `CHECKPOINT_LOADED`, `AUTH_READY`, `WS_CONNECTING`,
`WS_CONNECTED`, `HANDSHAKE`, `SUBSCRIBE_SENT`, `BARS_SUBSCRIPTION_BOUND`,
`BARS_RECEIVED`, `RESYNC_STARTED`, `RESYNC_COMPLETED`, `READY`, `BAR_PUBLISHED`.

On failures: `TRANSPORT_LOST`, `BACKOFF`, new generation; then repeat auth,
connection/binding/resync and confirmed cursor. `READY` means subscription +
range resync, **not model/live readiness**; `fresh_bar_observed` is separate.
Redis outage, corruption, revisions, auth failure and STOP remain distinguishable.
SOURCE_HOLD distinguishes an integrity/source refusal from SECURITY_HOLD.
STOP also cancels initial Redis/auth/connect and in-flight resync; it does not
wait for the next HTTP response before dropping/joining the owned WS pump.
`fresh_bar_observed` requires a recent WS-origin closed record, not merely a
recent REST recovery record. It is still not a latency/SLA qualification.

View an exported journal in Moscow time:

```text
python3 scripts/finam_md_log_view.py lifecycle.jsonl --tail 60
```

For a live stdin pipe, use `--stream` to render each incoming line immediately.
The viewer does not itself follow a growing file or connect to the VPS.

Local WS loopback traces carry `fixture-loopback-not-finam`. They must never be
presented as actual FINAM observations. Real broker logs require a separately
installed/authorized build and run; none has been started for this slice.

## Tests and remaining work

Local gates: auth/clock/rotation/cancellation, frame binding/snapshot/Decimal
negatives, typed logs,4 actual WS loopback generations, actual temporary Redis
append/readback/retry/revision/corruption, and2 killed fixture OS processes with
exact retained Redis prefix and no second append. The child entry is `cfg(test)`
only, not a production credential or endpoint override.

Default checks (no FINAM or existing Redis required):

```text
cargo test -p finam-md-gateway --offline --locked
cargo clippy -p finam-md-gateway --all-targets --offline --locked -- -D warnings
python3 -B -m unittest discover -s scripts -p test_finam_md_log_view.py
```

The original two ignored publication integration tests require `FINAM_MD_TEST_REDIS_URL`
pointing to a **new disposable local Redis, DB1–15**. Run each by its exact name
with `-- --ignored --test-threads=1`:
`real_redis_forgotten_receipt_duplicate_revision_and_corruption` and
`os_process_kill_then_restart_reads_exact_redis_prefix`. The additional ignored
`fixture_publication_child` is a parent-controlled helper, not a separate gate.
Do not point these tests at an existing operational Redis.

The local qualification composes the actual worker/supervisor with cfg(test)
loopback auth/history/WS transports and an actual temporary Redis. It exercises
reconnect/resync, a new gateway PID after SIGKILL, SIGTERM/join/exit0, and a TCP
proxy that drops the reply AFTER Redis commits APPENDED. Startup STOP is checked
during delayed auth and delayed history; missing bars field cannot produce READY.
The test-only loopback seam is absent from the operational executable. The
fixture HTTP adapter is not the production fixed-origin HTTP adapter; it supplies
synthetic FINAM-shaped evidence to the SAME admission and lifecycle driver.

Reproduce all explicitly selected Redis/composition parent tests, ordinary
unit tests, regressions, clippy/build/viewer checks, and retained evidence:

```text
python3 -B scripts/test_finam_md_gateway_local.py --output /absolute/new/evidence-directory
```

It starts only its own loopback Redis, uses DB15 and removes that process/directory.
It never calls FINAM or the VPS. Redis is nonpersistent FOR FIXTURES ONLY.

The tests do not prove real FINAM latency/rotation/soak, all gateway IO crash
frontiers, Linux/systemd behaviour, Redis server/power-loss durability, canonical
real terminal/EOD delivery or model parity. Those remain explicit acceptance work. Do not
attach shadow or advertise operational readiness. Do not reboot the VPS or
fault-inject P0.
