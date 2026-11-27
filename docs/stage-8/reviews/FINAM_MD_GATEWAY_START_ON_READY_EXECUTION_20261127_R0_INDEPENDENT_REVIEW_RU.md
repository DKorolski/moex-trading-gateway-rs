# FINAM MD-only START-ON-READY — независимый execution review R0

Вердикт: EXECUTION ACCEPT

Проверенный пакет: `FINAM_MD_GATEWAY_START_ON_READY_EXECUTION_20261127_R0.zip`.
Run ID: `md-gateway-20261127-r0`.
Manifest SHA-256: `799940726fe36267aa4c20e5dd436a368ab14e041bee8e2da5cdbb286e2ae94c`.
ZIP SHA-256: `bb1c3cdd4bfbe7cdfa42220fa873b0fe510ca6724c059e87c04e9491bb3e70ad`.
Source: `bb6ccc96690e09d50897a2a55ccd4b36feaece3d`.
ELF SHA-256: `4f02d2ebdfcb5c86190af1e445dbc26017d1727f48d54d06f1ae310b886906e6`.

## Scope / independently executed checks

- Recomputed exact ZIP and manifest hashes; matched uploaded sidecar. CRC, inventory, paths and regular-file checks PASS. Portable verifier independently ran on archive and extracted directory with original permission bits: 79 members PASS.
- Production ELF equals accepted 26-Nov R1 and exact Linux release. Previous R0/R1/release review files inside acceptance/ byte-for-byte equal earlier independent reports. Source and release ACCEPT unchanged. The old dated execution remains expired.
- All 17 SHA values in evidence/tested-sources.json match. Recomputed developer test-log and unit-syntax-log hashes; both match receipts. Independently ran `python -B -m unittest -v` in extracted package: 76/76 PASS (0.374 seconds in this environment). Tests use mocks, not provider calls or systemd dispatch.
- Compared prior R1 code directly: containment.py, service_gate.py, auth_calendar.py, clock_probe.py, redis_io.py, test_r1.py, verify_package.py unchanged. AST comparisons of host, clock, verify_own, revoke, start_own, stop, stop_owned, finish and main match. New wrapper concerns timing/readiness and diagnostics, not Rust.
- Rendered exact 10 unit previews from the saved preview timer geometry; 10/10 equal. Syntax PASS is based on saved Linux/amd64 evidence, not independently repeated native systemd. The read-only preflight evidence and protected before/after/reference bytes match. No independent live host or broker check performed.
- Replayed readiness.trading_window on original saved auth/Schedule bytes at the recorded capture time only; all three returned coverage exactly as in the saved reference-window-check. Recomputed each raw response byte count and SHA: 3/3. Reference capture 27-Nov-2026 09:59:14.493 MSK, auth expiry 10:14:17 MSK. Example T=10:02, H=10:47 MSK is historical example, not new admission. Reference schedules cover continuous trading through 23:50 MSK on 27-Nov. Runtime must collect fresh schedules and readonly auth; no reuse of expired reference auth.

## Focused findings / timing

1. `md_operator.py:114–151`: slow host/protected checks, clock check, auth/calendar collection, private config creation, port check and production check-config precede completion of ready receipt. `arm():153–178` then computes T/H and validates coverage and readiness before writing root stop-policy. `common.py:timing` freezes `T=ceil_to_minute(now+120s)`, H=T+2700s, start window [T,T+60s), prepare=T−60s. Readiness cutoff 22:58 MSK, T <=23:00 MSK, exact date. No future-session auto-rollover.
2. `readiness.py`: original raw Schedule hashes/status/completeness and receipt ages checked (<=120s at freeze), three instrument symbols and positive trading coverage of [T,H], no CLOSED/CLEARING intersection. Does not assert canonical M10 Plan admission. Ready receipt age <=5 min, same boot, exact account/binding, auth expiry strictly >120s away, original frozen input hashes. Root preflight + runtime's own auth/admission remain distinct.
3. `md_operator.py:168–200`: independent stop/emergency/finish timers armed and verified before enabling prepare; prepare local-only checks, rechecks guards before Redis START, then checks receipt and guards before MD START. Existing caller and in-unit final fences and per-role containment remain. If preparation misses window, no retry, no extension; already armed guards remain. Exact absolute H remains 45 min from nominal T, not from actual MD start; normal STOP at T+44m30s; emergency T+44m55s; H at T+45m. Actual observed run can be shorter because launch grace, preflight and STOP. Do not extend H to compensate.
4. `analysis.py:63–126` separates historical/context M1 from interval observed WS data and distinguishes recovery stages; safety_evidence retains prior forced/ambiguity/predeadline-empty logic. No forced reconnect, EOD/ALOR parity, model or order credit.

## Residual diagnostic P2 (nonblocking)

`recovery_observation.py:12–21`: attempt is recorded but not included in final recovered predicate. Independent pure Python counterexample `TRANSPORT_LOST(g1) -> BARS_SUBSCRIPTION_BOUND(g2) -> READY(g2) -> BAR_PUBLISHED(g2)` plus matching retained WS M1 returns reconnect=RECOVERY_OBSERVED and reconnect_attempt=NOT_EXERCISED. Accepted Rust producer emits WS_CONNECTING before subscription, and missing log sequence is otherwise checked; this is not evidence of a production transport fault or safety bypass. For the first smoke, check the full event chain in raw logs rather than relying on one bool; require attempt on same rebound generation and causal order in future diagnostic refinement. No separate pre-smoke implementation gate requested.

## Verdict and operator boundary

No new demonstrated P0/P1 in focused START-ON-READY delta. EXECUTION ACCEPT for this exact manifest, 27-Nov-2026 only. Keep already accepted source/ELF, 45-minute absolute bound, one consumed attempt, independent Redis isolation, no model/order/DB0/adoption/retry. No actual installation or execution permission granted by this review. Operator must separately authorize exact manifest and run ID before installation/arming. Fresh checks inside accepted procedure must succeed; if preparation/guards fail or window missed, HOLD, no re-pin/retry/rollover. The native host-wrapper lifecycle and actual FINAM behavior remain unobserved in this independent review. On success, review actual per-instrument M1/M10, natural reconnect, auth, Redis and STOP; no required reconnect when none occurred and no clean-session credit. If a natural loss occurs, confirm recovery only by original lineage and retained canonical WS data. No further source/release iteration requested before this smoke.

Environment: local Linux container, no VPS access, no FINAM calls, no installation, no timer enable, no systemctl/busctl outside mocked test paths. No live qualification claim.
