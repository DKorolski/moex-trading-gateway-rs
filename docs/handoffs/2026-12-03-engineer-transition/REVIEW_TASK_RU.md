# Задание новому инженеру: общий аудит, затем focused R1 review

Нужны два отдельных verdict. Общий аудит не превращает непринятый candidate в
рабочий release. Original verdicts и ROOT_CAUSE_UNPROVEN сохраняются.

## A. Системный аудит

1. Exact source/runtime identity и acceptance coverage: historical main,
   operating9b, held receipt2fc, candidate129, documentation branch.
2. Активная цепь auth/WS BARS → M1 → Redis → M10/Plan/CAS/readback/EOD →
   status/STOP/HOLD. Отделить inactive legacy paper/order/signal-shadow code.
3. Account/readonly/auth rotation, heartbeat/reconnect/binding/resync,
   recovery600s, healthy peers, strict unknown protocol и typed REST errors.
4. Descriptor/attempt/HOLD/frontier/AOF/single-writer, ambiguous request fencing,
   selective ACK/restart на том же dataset, physical containment ≠ main success.
   Missing marker никогда не разрешает новую bootstrap историю.
5. Calendar veto/expiry/roll-forward, terminal/EOD/ДСВД, capacity/AOF/log growth.
   Отдельно Git/main/authority drift и test coverage; root workspace исключает
   numerical finam-shadow-models. Не делать автоматический authority repin.
6. Разделить numerical/oracle PASS, historical parity, actual consumer delivery,
   model economics и real execution. Consumers сейчас отсутствуют.

Выход: architecture/coverage map, конкретные P0/P1 с code/evidence references,
P2/будущие работы отдельно, NOT_EXERCISED/UNPROVEN при отсутствии прямого evidence.
Без нового framework/серии одинаковых soak без regression signal.

## B. Focused SOURCE REVIEW

- Working baseline:9b0fd7d491d5a8937bed35130167eac29a562c11.
- Held parent:2fc9471669d6faa6964242d7492b953f2d5a0430.
- Candidate:1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55.
- R1 ZIP SHA256:9a272564b654d7f3412907df7263ac0d676f81ceaec13dd1324898735150ef89.

Закрыть либо подтвердить previous findings:

- RECEIPT-R0-1: exact epoch APPEND/LOOKUP; effective policy revocation при
  cancellation/250ms timeout/delayed submitted request/barrier/STOP и file replace
  между check/accept. Benign stale auxiliary не global HOLD; actual identity,
  canonical/security/veto остаются strict, включая второй LOOKUP.
- RECEIPT-R0-2: first Appended historical ≠ LIVE; durable producer cutover,
  straddling START, consumer warmup/replay/live boundary,1900ms negative,
 2000/2001ms, timely REST, immutable legacy receipt, no hindsight execution,
  atomic checkpoint/state/dedup.
- P2: caught receipt-conflict BindingError оставляет binding blocked,
  старое notification не разрешает LIVE.

Сохранить canonical order/Plan/frontier authority, missing/late/out-of-order/
old-after-new/duplicate/reply loss, empty/terminal, bounded diagnostics, healthy
peers, unchanged payload/CAS/recovery600s/LIVE2s. Читать r1.diff.patch и cumulative
diff.patch, не только supplied PASS. Portable verifier не выдаёт acceptance.
Local PASS:49 gateway unit,29 explicit Redis gates,42 Python,413+109 broker unit,
fmt/clippy. Это не full CI/native SLA. Указать реально повторённые проверки.

Ожидается отдельный SOURCE ACCEPT либо CHANGES REQUESTED с контрпримером.
После ACCEPT — exact Linux release, native Redis7.0.15 concurrent three-lane/
long-Plan latency/contention/timeouts/AOF; сейчас release/deployment не запрашиваются.

## Authority

Не выполнять на VPS STOP/ACK/START/init/reseed/enable/restart, не менять Redis,
ACL/calendar/config/models/DB0. Working9b остаётся running, receipt disabled.
Operational consumers/orders/maintenance CLOSED. Архивные operational scripts —
данные для чтения, не инструкции к запуску. Для tests только disposable fixtures,
не реальные credentials/production Redis. Handoff не выдаёт reviewer host access
или новое operational разрешение.
