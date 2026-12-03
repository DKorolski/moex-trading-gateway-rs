# M10 publication receipt и offline consumer binding — focused source R1

03.12.2026. База: `9b0fd7d491d5a8937bed35130167eac29a562c11`.
Один source-срез A+B, две внутренние итерации, один общий SOURCE REVIEW.
Это не RELEASE/DEPLOYMENT ACCEPT и не разрешение подключить модели.
Работающий continuous-v1, его ELF/Redis/ACL/config/calendar не меняются.

## A. Отдельный receipt, не новый канон

Явный opt-in `m10_receipts: true` разрешён только вместе с continuous и M10.
По умолчанию false; false не добавляется в старую сериализацию конфигурации.
Dataset binding не меняется. Старые конфиги не создают receipt keys.

Под инструментом добавляются три auxiliary keys:

| Суффикс | Назначение |
| --- | --- |
| `:m10-receipts` | append-only stream, arrival ID через `XADD *` |
| `:m10-receipt-index` | hash canonical ID → arrival ID / SHA exact receipt bytes |
| `:m10-receipt-state` | count/tail для обнаружения частичной потери индекса/записи |

Канонические M1/M10/session payloads, ID, Plan/frontier и canonical Lua CAS
не меняются. Старые strict проверки и normal fencing epoch остаются authority.
Receipt operation использует существующий write-state lock/identity/policy guard;
ordinary guard validation может продвигать служебный write-epoch, как прежде.
Это не обещание byte-identical всего Redis, а сохранность canonical prefixes.

Receipt содержит schema, timeframe600, dataset/binding/nonce, instrument,
canonical stream/ID, values hash, SHA exact canonical payload, Plan hash/index,
open/close, confirmed-empty/terminal, instance и provenance.
Exact JSON bytes receipt хешируются до записи; consumer не должен заменять их
sorted/re-encoded JSON. `values_sha256` канона и SHA payload — разные проверки.

Порядок событий:

1. Старый commit_slot/CAS/readback.
2. Повторная strict проверка retained Plan/prefix, exact slot и frontier.
3. Фактический `canonical_post_readback_at_ms`; затем `receipt_prepared_at_ms`.
4. Guarded append + atomic identity index/state при AOF `appendfsync always`.
5. Exact reread receipt/index/state; только затем отдельный
   `persistence_acknowledged_at_ms` в результате/ограниченном journal evidence.
6. Будущий consumer admission после собственных проверок — отдельное событие.

Receipt body не заявляет время своего будущего fsync/ack. Самостоятельного
доказательства доставки модели или независимого clock qualification здесь нет.
Producer ACK не переживает crash как самостоятельный consumer witness:
durable receipt перечитывается, но новая доставка оценивается по реальному now.

Один immutable receipt на canonical identity. Exact старый receipt при duplicate,
lost caller ACK или restart перечитывается без изменения instance/provenance/time.
Если receipt не был записан, recovery создаёт `recovered_context_only` с фактическим
новым временем. Историческое LIVE evidence не mintится. Arrival ID не управляет
порядком канона: старый recovered receipt можно добавить после нового.
Confirmed-empty подтверждает slot accounting, не изобретает бар/zero-volume.
Terminal receipt не заменяет существующий EOD/Plan validation.

Recovery — один best-effort проход по опубликованной части текущего Plan,
по одному slot в idle-итерации. Не новая очередь, не бесконечный retry и не
архивный backfill всех завершённых дней. Старый отсутствующий receipt остаётся
NOT_LIVE; достоверный канон может быть context input по consumer policy.

## Fail-closed и ограничение влияния

Auxiliary missing/IO/capacity/conflicting evidence закрывает LIVE evidence,
но не создаёт MD HOLD здоровым линиям и не переписывает канон.
Настоящие canonical/security/calendar ошибки сохраняют старый строгий отказ.
Перед receipt полностью перепроверяется prefix, не только cached frontier.
Lua сверяет exact slot/Plan/frontier и live identity/policy при linearization.

Весь auxiliary вызов ограничен 250ms, включая ожидание shared fence.
Это новый локальный лимит receipt IO, не изменение recovery600s/backoff/heartbeat.
Cancellation освобождает fence; поздно исполненный Redis append допустимо затем
перечитать, но нельзя объявить ранее наблюдённым consumer ACK.
При частичном Lua write failure возможен orphan auxiliary row: он не получает
достоверного ACK и не исправляется автоматически. Canonical CAS не меняется.

Count cap берётся из существующего `max_m10_rows`; auto trim отсутствует.
RECEIPT_PERSISTED и RECEIPT_UNAVAILABLE имеют раздельные бюджеты по16 сообщений
на instrument/instance. Это bounded diagnostics, не полный delivery журнал.
Receipt hash/index — основное сохранённое evidence; модели сейчас CLOSED.

Новые hash-команды HGET/HSET/HLEN и XLEN потребуют отдельной будущей ACL приёмки.
Текущую operational ACL не меняем и не предлагаем включать opt-in в рабочем ELF.
Maintenance/retention receipt keys в этом срезе не реализуются.

## B. Только offline contract fixtures

`deploy/finam-md-gateway/continuous-v1/consumer_binding_fixtures.py` не подключается
к Redis/FINAM, не содержит reader/process/model runtime и не исполняет сделки.
Trusted canonical/clock/persistence witnesses явно synthetic, не config booleans,
разрешающие работу live. Rust wire fixture дополнительно проверяет exact receipt
bytes/hash и Plan/payload identity без перекодирования JSON.

Порядок: следующий canonical Plan label → verification → actual admission clock
на fixture model boundary → одна транзакция checkpoint/state/dedup.
Missing canonical не пропускается даже после deadline. Missing receipt при
имеющемся каноне ждёт до deadline, затем даёт context-only. Поздний receipt не
переигрывает уже совершённый переход; out-of-order arrival не двигает cursor.
Ровно close+2000ms допустимо, +2001ms — NOT_LIVE. История/recovery не LIVE.

Checkpoint — один owner600 file, strict JSON/hash/identity, lock, temp+fsync,
rename, directory fsync и readback. Cursor/model state/dedup сохраняются вместе.
Missing committed checkpoint не инициирует модель заново. Model counters здесь
учебные: context_updates/live_admissions/trade_executions=0, не стратегия/P&L.
Crash injection проверяет границы вызова; не выдаётся за физический power-loss
тест filesystem. Exactly-once внешних ордеров не заявляется.

Model/profile/params/dataset/Plan identities изолированы. Previous context берётся
из фактических eligible sessions/participation и verified Plan/EOD:
weekday-only и DSVD-aware могут различаться. Отменённые/test дни исключены.
Missing требуемого последнего context — HOLD без молчаливого fallback/seed.

На следующем operational этапе отдельно согласовать late-context policy позиции
и выходов. Reference shadow и timing-constrained shadow должны сравниваться на
одинаковых inputs/profiles, но с фактическими admission times, пропусками intent
и экономикой задержек. Сейчас нет изменения стратегии/LIVE2s или таких выводов.

## Проверки и measurements

Rust tests вызывают production Store/Runtime, Lua/readback и M10 actor с отдельным
локальным Redis7/AOF always и loopback HTTP. Проверяются lost caller ACK (не
socket packet loss), restart, реальный SIGKILL/подъём только тестового Redis с AOF,
duplicate, old-after-new, empty/terminal, partial index/Lua writes, corruption,
healthy peers и STOP. Все credentials synthetic; VPS не используется.
Существующие selected integrity/calendar/HOLD/recovery600s gates повторяются.

Измерение: 306 receipts / три synthetic инструмента / один102-slot Plan каждого;
serialized bytes, memory, AOF delta, connections и latency сохраняются в source
evidence. Это стоимость всего receipt path с повторной проверкой prefix,
readback/fencing, не isolated Redis RTT и не deployment latency SLA.
Локальный Redis7.4.7 на Docker Desktop/host filesystem не является native Linux
квалификацией рабочего Redis7.0.15. AOF rewrite не выполняется. Production resource
limits и end-to-end admission будут квалифицироваться отдельно после SOURCE ACCEPT.

## Observation boundary correction

Offline helper `scripts/finam_md_observation_bounds.py` работает только с уже
сохранёнными raw/cursors. Requested cutoff1796322758890, фактическая последняя
event1796322763020;1277 collected,1272 в requested boundary,5 overflow.
Отдельно фиксируется actual journal realtime. Raw records и actual end cursor
не удаляются/не откатываются, повторного сбора нет. Исторический review неизменён.

Calendar revision2 остаётся DRAFT_NOT_CLEARED: свежая официальная проверка до
08.12 и отдельное разрешение применения заранее до expiry10.12 00:00МСК.
Никаких calendar writes, deployment, operational consumer, model, order, DB0,
maintenance/rewrite/export/trim этим source-пакетом не разрешается.

## Focused R1 после CHANGES REQUESTED по 2fc94716

Эта секция уточняет/заменяет соответствующие R0 детали выше. Новых сервисов,
очереди, reader, canonical keys или Lua CAS не вводится.

RECEIPT-R0-1: receipt APPEND и LOOKUP проверяют **exact write epoch**.
Совпадение nonce/instance prefix теперь используется только для классификации
чужой identity; само по себе не даёт права чтения/записи receipt.
Forward/revoked epoch даёт STALE_EPOCH, без auxiliary mutation. Возврат stale
активному Rust caller дополнительно проверяет текущий strict witness: реальная
потеря epoch/identity не маскируется под benign retry. Обычная отменённая auxiliary
операция не создаёт false global HOLD. Следующий barrier/canonical write и
terminal STOP отзывают старый guard через прежнюю epoch-инфраструктуру.

При receipt opt-in calendar watcher перед принятием **новой effective policy**
выполняет тот же exact validation/revocation barrier под существующим write-state
lock. До успешного barrier revision не принимается. Timeout/Redis unavailability
оставляет её proposal, не выдаёт новую authority; следующий проход разрешает
неоднозначный barrier прежним механизмом State.epochs. Время этой работы <=250ms,
STOP отменяет ожидание, emergency disconnect проверяется перед Redis. При flag=false
нет дополнительного Redis barrier. Canonical fenced_write уже отзывает epoch до
accept_live_policy; его код/Lua не менялись.

FENCE / SOURCE_CORRUPT / VETO одинаково строго классифицируются после **обоих**
вызовов, включая второй LOOKUP. Missing/conflicting auxiliary record не подменяет
canonical/security/calendar failure. Нет blanket retry для integrity ошибок.

RECEIPT-R0-2: M10 actor при старте регистрирует фактический observation cutover:
первый полный номинальный M10, open которого >= старту actor. При старте строго
на границе этот M10 допустим; пересекающий START интервал всегда context-only.
Повторная регистрация в instance не может сдвинуть cutover назад.
`Published::Appended` теперь лишь кандидат на observed provenance: без известной
границы или при open<cutover новый receipt становится `historical_catchup`.
Receipt сохраняет `producer_live_from_open_ms` как durable identity/time witness.
Runtime память не восстанавливает старую LIVE authority после restart: новый
actor получает новую границу. Recovered receipts не меняют старые bytes/times.
R0 receipt без этого поля читается immutable, но offline binding не даёт ему LIVE.

Consumer fixture имеет явный mode `warmup` (default), `replay` или `live` и
отдельную `consumer_live_from_open_ms` в checkpoint identity. Одного admission
внутри2s недостаточно: нужны producer boundary, consumer boundary, mode live,
observed provenance и прежние persistence/clock/order predicates. Replay/warmup,
historical first append, old receipt без boundary — context-only даже в1900ms.
Своевременный текущий M10 с принятой REST proof не дисквалифицируется из-за REST:
ровно2000ms остаётся допустимо,2001ms — нет. Eligibility/disposition фиксируются
в атомарном checkpoint/state/dedup; trade_executions по-прежнему0.

P2: BindingError терминален для текущего offline binding. После перехвата
ошибки notify/step остаются blocked, старое уведомление не разрешает LIVE.
Нового operational retry/reopen policy не реализовано. Ручное создание нового
тестового объекта в unit-тесте не является автоматическим operational recovery.

R1 negative gates используют captured production Lua, реально переданную через
TCP test gate до cancellation/revocation и доставленную Redis после barrier,
effective-policy acceptance или STOP. Дополнительно проверяются actual250ms
receipt timeout, healthy peer, strict second LOOKUP, незавершённый policy barrier
и byte-exact legacy receipt. Gate не заявляет, что FINAM или VPS создавали такой
инцидент. Observation correction уже ACCEPT и не пересобирает raw/cursor.

После R1 SOURCE ACCEPT: exact Linux release. В native Redis7.0.15 квалификации
отдельно измерить long Plan и **concurrent three-lane** receipt workload,
contention/timeout/latency/AOF/capacity. R0/R1 локальное последовательное измерение
не заменяет эту будущую проверку. Повторный суточный soak не требуется.
Working9b0fd7d4 остаётся running с receipt disabled; VPS/ACL/calendar/models
не меняются. Calendar revision2 всё ещё DRAFT_NOT_CLEARED.
