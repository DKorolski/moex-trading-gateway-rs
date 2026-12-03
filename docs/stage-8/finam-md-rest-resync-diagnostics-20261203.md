# FINAM MD: focused REST-resync rejecting-branch diagnostics, 03.12.2026

Baseline: accepted source `79831a0202445746e4750d3fa15551e8202ba0b4`.
Independent observation accepted; current continuous process is DEGRADED with
the original IMOEXF:60 `PROTOCOL` HOLD. Its root cause is **UNPROVEN**.
This source slice neither claims to repair that incident nor identifies it
with the older RI incident. No operating VPS files/state are changed.

## Small additive boundary

The existing fixed-origin GET client adds `fetch_closed_m1_primary_diagnosed`.
It retains safe metadata while reading the same bounded `CompletedBody`, so
an outer cancellation/deadline can report headers and byte count already seen.
Legacy `fetch_closed_m1_primary`, Schedule and their broad failure groups remain
compatible; no endpoint override, TLS change, redirect or retry loop is added
to transport. The operational M1 resync uses the diagnosed path. M10's accepted
fetch/admission policy is unchanged.

`REST_RESYNC_REJECTED` records exact FETCH / ADMISSION / INVENTORY stage,
finite typed reason, original PrimaryGetFailure group for fetch, instrument,
connection/auth generation, attempt ordinal within this resync, request range,
available request/observation timestamps, HTTP status/completion/length/hash.
Admission retains the exact ClosedM1SnapshotError variant before mapping to
the existing fail-closed error. Missing evidence parts are explicitly diagnosed;
known-M1 absence remains CanonicalIntegrity, not ordinary Protocol/Timeout.

No raw body, response/provider error text, token, account, URL, subscription key
or headers enter the diagnostic. A body hash is full-body only after complete
transport, not a truncated-prefix hash. Two independent limits of16 records
per instrument/process reserve terminal diagnostics even after repeated
temporary failures. Further occurrences remain counted in runtime status.
Existing WS rejection/control and candidate diagnostic budgets are unchanged.
The human log viewer renders only the additional closed vocabulary/numbers/hash.

## Retry table (REST-resync only)

| Classified failure | Decision |
| --- | --- |
| HTTP408/429/500/502/503/504 | Existing Read recovery, existing600s ceiling/backoff |
| Timeout/deadline before response headers | Existing Read recovery |
| Connect error with positively identified temporary socket error | Existing Read recovery |
| HTTP401/403, missing token | AuthBinding, fail-closed/shared security policy |
| Other HTTP, including501/599 | Protocol, fail-closed |
| Unknown transport/TLS/DNS error not proven temporary | Protocol, fail-closed |
| Body truncation/read/decode/length/limit; deadline after response headers | Protocol, fail-closed |
| Any snapshot Identity/Range/Transport/Body/Freshness/Bar/Conflict/etc. | Protocol, fail-closed, exact variant logged |
| Missing already-known admitted M1 | CanonicalIntegrity, fail-closed; prefix unchanged |

No blanket `Protocol`, `Integrity` or snapshot error becomes retryable. The
existing worker recovery owner performs the bounded reconnect/resync; the GET
client itself issues a single request. No successful empty snapshot resets a
known-prefix failure. REST catch-up records remain `rest_recovery`, never LIVE.

## Targeted verification, no operational smoke

`python3 -B scripts/test_finam_md_gateway_local.py --rest-resync --output <new-dir>`
uses its own disposable loopback Redis and cfg(test) HTTP/WS seam, not FINAM/VPS.
Tests execute actual resync/worker/supervisor and continuous HOLD persistence:
transient recovery, immutable known prefix, invalid/foreign/truncated snapshots,
unknown HTTP, authentication, missing-known integrity,600s exhaustion, STOP
during body fetch/backoff, body-deadline metadata, independent healthy M1/M10,
and stopped-process durable HOLD. The existing safety regressions are selected
explicitly; no repeated capacity campaign or operational soak.

Broker unit loopback tests exercise the **production** bounded HTTP reader,
status classifier, body/decode/size checks and metadata surviving cancellation.
Gateway tests use the already accepted cfg(test)-only physical-origin seam;
release has no fixture route/configuration. Direct Rust admission tests cover
exact snapshot variants, diagnostic redaction and independent record budgets.

Unchanged strict surfaces are pinned against baseline: auth, heartbeat/backoff
and Recovery, WS protocol, canonical M1/M10 values/aggregation/CAS/readback,
dataset/calendar/single-writer fencing, maintenance policy, schemas/configuration,
consumer contract/LIVE2s, deployment envelopes. Consumers/models/orders/DB0 closed.

## Next operational gate, not authority granted by this package

After focused SOURCE ACCEPT and exact RELEASE ACCEPT, propose one managed
STOP MD → verify existing dataset/frontiers/attempt/holds → separately authorized
acknowledge of **only IMOEXF:60** → START exact new ELF on the SAME dataset.
Redis remains running; no init, re-seed, new namespace or trim. Restored history
has no LIVE credit. No automatic restart or new24h soak. Deployment acceptance
and owner authority are still required; this source package grants neither.

Current read-only observation continues separately. Calendar revision1 expires
10.12.2026 00:00MSK; replacement still needs separate approval in advance.
