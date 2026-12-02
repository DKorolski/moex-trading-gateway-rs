# MD continuous lifecycle — aggregate source review map

Историческая карта R0 (`8a0c4982`), не текущий SOURCE ACCEPT. Четыре P1 и focused
R1 исправления: [R1 source map](finam-md-continuous-focused-r1-20261202.md).
В R1 canonical Lua сохранён, Rust call-site `commit.rs` обёрнут fence.

02.12.2026. Один source-срез после PLAN ACCEPT, две внутренние части, общий review.
База0254ba61fa02625a28746b39bae70ae46aa14890; result01Dec остаётся принятым,
старый overnight HOLD/RI ROOT_CAUSE_UNPROVEN неизменны. Source review ещё требуется.
VPS/FINAM/DB0/старые services/models/orders не затрагиваются.

## Реализация

1. `config.rs`, `service.rs`, `continuous.rs`: explicit schema2 continuous без
   finite expiry; bounded schema1 сохранена. Dataset/instance раздельны; файл-lock
   до сетевого reopen; вне Redis sealed descriptor, nonce, OPENING/RUNNING/terminal
   attempt и durable per-lane/global HOLD. Незавершённый процесс без HOLD не clean.
   Normal restart проверяет exact prior tails и весь retained M1/M10/Plan/EOD.
   Явное acknowledge одноразово привязано к observed hashes, не ремонтирует corruption.
2. `continuous/disk.rs`, `data.rs`, `maintenance.rs`, `operations.rs`: AOF/noeviction/
   resource checks, ручная archive-before-retire retention и AOF rewrite под тем же
   lock. Pending operation блокирует run; partial Lua не считается rollback.
   Retention сохраняет open/last-EOD/M1 tail/frontier и не меняет hot CAS.
   Однодневный публичный bounded export без credentials/private inputs/AOF.
3. Runtime policy перед publication/Plan и отдельный1s disconnect guard: quiet,
   exceptional veto и exchange disconnect различаются. Monotonic revision+body
   сохраняются между restart. Invalid/expired policy — fail closed.
4. Отдельные process/per-lane status, retained counters, current HOLD, auth,
   actual WS DATA, M10 accounting, ресурсы. Файловый status не fresh Redis receipt,
   process PID не model READY. Source-only host units: Restart=no, независимый
   durable Redis, isolated bounded journald; root exit witness разделяет axes.
5. Consumer contract + pure offline fixtures; ни reader loop, ни operational
   checkpoint, ни producer receipt publisher не добавлены. Delivery<=2s и durable
   post-readback receipt остаются обязательными будущими admission conditions.

`m10/store/commit.rs`, `protocol.rs`, `recovery.rs`, `auth.rs` не меняются.
Production `m10/slot.rs` не меняется: добавлен только cfg(test) генератор synthetic
retained history для7/32-day fixtures, не перенос timestamps настоящего evidence.
Изменения fixture OHLC RI соблюдают tick10; остальные модели/strategies неизменны.
Нет нового broker transport/framework и повторных real-provider soak.

## Проверка

Единый reproducible local gate: `python3 -B scripts/test_finam_md_gateway_local.py
--output <new-evidence-directory> --accepted-snapshot <original-public-snapshot>`.
Используется только созданный harness loopback Redis с AOF во временном каталоге.
Тест AOF restart создаёт свой дополнительный server; оба освобождаются. Обычный
локальный Redis6379, DB0, VPS и FINAM не используются. Fixture subprocesses не
засчитываются отдельно как родительские integration gates.

Целевые production-path Rust tests: schema/24h virtual clock; process SIGKILL и
явный ACK; sticky protocol/security HOLD + healthy peers; STOP auth/resync;
calendar publication veto/disconnect; shorter M1 vs M10 retention и EOD/reopen;
archive/Redis/floor interruption, actual ACL denial и partial-trim replay;
missing marker/empty store/corruption; AOF server SIGKILL/reopen; managed rewrite,
quota/free-disk guards и bounded export. Исходные600s/candidate/CAS/reply-loss/
protocol/STOP regressions и strict replay старого overnight snapshot сохранены.
Unit tests не превращают missing/failed persistence metrics в health PASS.
Python gates: log-view safe instance/veto, unit policy/exit axes и consumer examples.

Source pins сохраняются до/после всех gates, плюс normal regressions broker-core/
broker-finam, clippy-Dwarnings, fmt и проверка отсутствия fixture seam в обычном ELF.
Итоговые stdout/stderr/commands/summary находятся в source review evidence, не в Git.

## Измерение и честные ограничения

Локальная synthetic capacity fixture:3 instruments *102 M10/day;21420 hot M1 за7d,
9792 M10 за32d,192 Plan/EOD. Предварительный local run дал около79MiB Redis used
memory, AOF около76MiB до и17MiB после actual rewrite; final package повторяет
измерение на неизменном source и содержит исходный INFO, не только округление.
Это Mac/Redis8 local evidence, не native Linux/Redis7 limits, fork/COW peak или
power-loss qualification.512MiB в fixture — тестовый cap, не deployment request.
Финальные MemoryHigh/Max, AOF reserve, archive90d quota/offload и disk limits
назначаются после target измерения на exact release/deployment. Не задерживать MD
ради автопрун: первая эксплуатация допускает managed retention при запасе ресурсов.

Archive90d — срок ручного обслуживания; автоматического удаления нет. Byte quota
включает control/state, archives, exports и staging; exhausted capacity не удаляет
protected prefix. SystemMaxUse journald не строгая byte guarantee из-за active file.
Сейчас проверяется source envelope, реальная Linux journald rotation/UID999/units/
STOP witness — последующая exact-release native qualification, не уже полученный PASS.
Redis dir и state должны иметь одинаковый st_dev для доказанного disk reserve.

Known conservative limitation: exceptional veto на обязательном M10 открытого Plan
даёт CalendarVeto HOLD, без фальшивого EOD/пропуска. Direct exchange disconnect закрывает
upstream; автоматический session cancellation/restart/reconfiguration не реализуется.

Следующая граница: общий SOURCE ACCEPT → exact Linux release → deployment acceptance
и отдельное разрешение → постоянный MD под наблюдением. Не автоматический24h soak.
Operational consumers и2s binding — отдельная будущая задача, до неё CLOSED.
