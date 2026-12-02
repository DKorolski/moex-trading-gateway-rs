# Continuous lifecycle — focused R1 source correction

02.12.2026. R0 review8a0c4982: architecture/scope accepted, SOURCE CHANGES REQUESTED.
Один focused R1, не новый design/architecture/native/operational цикл. VPS, FINAM,
DB0, прежние services/models/orders не используются. Old overnight HOLD и RI
ROOT_CAUSE_UNPROVEN сохраняются: эти source defects не доказанные реальные причины.

## CONT-R0-1 — identity на границе каждой записи

`continuous/fence.rs` оборачивает исходные literal APPEND/COMMIT. Canonical Lua,
schema, exact-inventory CAS/readback не заменяются. Shared admission mutex берётся
только на Redis mutation/readback, не на REST/history/WS ожидание. Bounded mode
использует прежние scripts/arguments. Schema2 worker без Runtime отвергается.

Atomic gate проверяет exact dataset/started/retention/archive bindings, известные
M1/M10/session tails и M10 frontiers трёх инструментов. Missing/foreign/regression
не становятся bootstrap, даже если INFO здоров и ConnectionManager переподключился.
Checkpoint/session/recovery probe также проверяют witness. Identity failure —
sticky global HOLD. STOP не заменяет прежние проверенные точки пустыми/регрессией.

Служебный `:write-epoch` создаётся только explicit init, не является каноном.
Atomic readback-barrier меняет epoch и запрещает отложенные команды прежней попытки.
До await в RAM сохраняются literal before/after и выданные epochs: потерянный reply
или STOP после Redis SET не теряет возможный эффект самого readback. Варианты
ограничены2048 и удаляются после подтверждения; это не distributed leader service.
Terminal witness bounded3s; отсутствие proof не даёт terminal orderly.

Normal restart сравнивает durable attempt epoch + full retained audit. Crash требует
explicit ACK. Missing started не восстанавливается обычным restart. Только явный
ACK разрешает started для доказанно пустого ещё не стартовавшего dataset с init
epoch. Unqualified R0 continuous metadata не мигрируются; первый deployment — новый
изолированный пустой dataset. Legacy bounded config того же namespace запрещён.

## CONT-R0-2 — policy после REST и на atomic admission

Early permits — precheck. После async preparation mutation gate читает свежую
protected policy под тем же mutex; M1/M10/Plan/EOD проверяются одинаково, включая
labels session. Redis TIME внутри wrapper проверяет actual clearance interval,
поэтому expiry во время очереди блокирует исходный script до canonical mutation.

Atomic file replace — PROPOSAL. Effective transition сериализуется с уже начатым
admission: сначала его result/readback, затем acceptance revision, затем следующие
admissions. Оператор ждёт revision/hash receipt (`calendar-revision.json` или status
effective fields/`calendar_proposal_effective=true`), а не объявляет file mtime
моментом активации. Для обновления без in-flight admissions: STOP/quiesce → update →
revalidate/resume. Нет retroactive переписывания канона. Durable calendar-history
запрещает higher revision молча удалить/сузить прежние official windows; нет auto
aging-out. Это консервативно до отдельного согласования replay horizon.

Независимый calendar watcher проверяет каждый1s expiry/invalid/direct disconnect,
не ждёт Redis INFO или admission mutex для emergency STOP. Fixture проверяет signal
<1500ms и фактический WS join<2500ms при pending resource probe. Это local evidence,
не новый VPS hard-deadline predicate. Ordinary quiet не вызывает STOP. Recovery600s,
heartbeat/backoff, агрегация, auth/protocol и LIVE budget2s не меняются.

## CONT-R0-3 — unpersisted failure не становится orderly

Unsafe/failed устанавливаются до durable HOLD write. Успех снимает только свой
временный unsafe, не предшествующий unproven failure. Transient отказ holds rename
с последующим исправным диском и физическим STOP сохраняет RUNNING/blocked attempt.
JoinError/panic обрабатывается и в основном select, и при STOP drain. Fully persisted
per-lane holds по-прежнему позволяют restart здоровых peers. Restart=no.

Negative tests используют настоящий Disk::write после write/fsync перед rename и
реальный Tokio JoinError в production drain classifier; normal restart отвергается
до explicit inspect/revalidate/ACK. Main FAILED и physical containment раздельны.

## CONT-R0-4 — positive EOD, не возраст

M1 floor останавливается на раннейшей строке дня без full-audit EOD. M1-only
bootstrap/context, отсутствие Plan или только более поздний EOD не дают retirement
права. При задержке floor может остаться больше hot данных; shortage → CAPACITY,
не удаление защиты. Open/last-EOD, separate M1/M10 floors сохранены.
Подтверждённый Plan также должен покрывать время retiring M1: EOD того же дня
не даёт права удалить контекст вне его Schedule. No-Plan range с floor0 пуст.

Archive v2 сохраняет EOD + полный Slot proof набор каждого retiring M1 day.
До trim и pending replay проверяется Eod::build==original и принадлежность каждой
retiring M1 подтверждённому дню. EOD scope остаётся retained-plan inventory only,
не fake full-market-day proof. Archive-before-trim, literal partial-Lua guards и
strict CAS не ослаблены. Непроверенный R0 archive v1 не разрешает destructive replay.
Auto trim/prune не добавлены;7/32/90 и final target sizing остаются deployment gates.

## Verification / next gate

`python3 -B scripts/test_finam_md_gateway_local.py --continuous-r1 --output <new-dir>
--accepted-snapshot <original-public-snapshot>` — одна строка. Protected workspace
с доверенными ancestors, не world-writable `/tmp`. Только собственные disposable
loopback Redis и HTTP/WS fixtures, включая same-address replacement/AOF. Нет provider
smoke/soak и повторения capacity/bounded campaigns. Итоговые logs/pins в R1 пакете.

P2 status: recent WS отдельно от READY current generation; prior Plan/unknown Schedule
не дают accounting_current. Это file-only, не model readiness. Operational consumers
CLOSED; durable post-readback receipt + actual delivery<=close+2000ms — будущий gate.

После SOURCE ACCEPT: exact Linux release, native Redis7 writer/maintenance ACL
(TYPE/TIME/GET/SET/XRANGE/XREVRANGE/EVAL*/SCRIPT|LOAD и MULTI/EXEC STOP readback), UID999,
changed lifecycle/cancellation/rebind/STOP, independent post-hook containment и
RSS/COW/disk/journal costs. Writer не получает DEL/XTRIM/FLUSH*/CONFIG|SET или broad
privileges. Затем deployment acceptance/owner permission и наблюдение постоянного MD.
