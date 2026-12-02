# FINAM MD — минимальный continuous lifecycle

Дата: 02.12.2026. Статус: PLAN ACCEPT владельца; реализация проходит source gates.
Не SOURCE/RELEASE/DEPLOY ACCEPT. VPS не изменён. Это принятая спецификация одного
source-среза, а не предложение нового промежуточного design review.

Уточнения acceptance: single-writer также для restart/maintenance; crash без HOLD
не является clean exit; retention7/32/90 — исходные fixture-параметры, управляемое
обслуживание без автоматического trim допустимо. Первый deployment — Restart=no.
Exceptional veto отличается от quiet и от прямого требования отключить шлюзы.
Operational consumers закрыты; durable post-readback receipt + фактическая доставка
до close+2000ms — обязательная будущая граница. Итоговый source review общий.

## Принятая база и границы

- Source: `0254ba61fa02625a28746b39bae70ae46aa14890`.
- ELF: `c5feacb69fafc159fd4171511f7cb10759625e4ecabc9031865b483cb1b0dab4`.
- RESULT ACCEPT: `md-gateway-focused-active-20261201-r0`.
- Result ZIP SHA-256: `e92ded1f26cf682bf2f9cc11568f858d1ffa09fad89d83027058a801ae404ece`.
- Независимый review: `FINAM_MD_FOCUSED_ACTIVE_RESULT_20261201_R0_INDEPENDENT_REVIEW_RU.md`;
  checks: одноимённый `INDEPENDENT_CHECKS.json` из Downloads владельца.
- 282/282 due M10, 60 observed M10, 9/9 зарегистрированных candidate conflicts
  сошлись. Один conflict относится к boundary, восемь — к fully observed.
- 49/60 observed M10 подтверждены в пределах двух секунд; 11/60 — позднее.
  Это source observation, не доказанная доставка модели в пределах двух секунд.
- Старый overnight HOLD_OR_PARTIAL и RI ROOT_CAUSE_UNPROVEN не переоцениваются.

Не менять агрегацию, canonical schema/CAS, heartbeat/backoff, recovery600s,
protocol classification, auth binding/expiry, стратегии и order layer.
Riskgate, operational shadow consumers, DB0 и старые контуры вне среза.
Не назначать автоматически новый суточный soak или одинаковый active smoke.

## Что уже есть в source

- `config.rs`: явный приватный config и namespace, но только finite run1..86400s.
- `service.rs::supervise`: независимые M1/M10 задачи и инструменты, SIGINT/SIGTERM,
  stop channel и bounded join; security/auth/clock отказ останавливает группу.
- `publication.rs::checkpoint`: retained M1 tail/reopen с validation.
- `m10/store/commit.rs::prefix`: reread/validation retained slots и frontier;
  Lua exact-inventory CAS/readback; нельзя заменять новой простой записью offset.
- `m10/store.rs::session`: Plan/EOD и проверка полного retained EOD inventory.
- `m10.rs`: смена сессий и terminal REST/EOD; исторический Plan проверяется по
  собственному сохранённому календарю, а не новым выдуманным timestamps.

Это одна доработка существующего executable, не новый gateway/framework.

## 1. Явный lifecycle и идентичность

Сохранить schema1/finite bounded config и старые регрессии. Для continuous
ввести явно отличимый config version/mode; отсутствие duration и значение0
не должны молча превращать bounded-конфигурацию в бессрочную.

Continuous не имеет finite timeout в supervisor; SIGINT/SIGTERM/join остаются.
Отказавшая M1/M10 задача не становится READY только потому, что процесс жив.
Прекращение всех задач с ошибками не превращать в успешный quiet process.

Разделить стабильный dataset identity и новый process instance identity.
Предлагаемый новый prefix: `finam_md_v1:continuous-v1:<instrument>:...`.
Это новый изолированный dataset, не переименование/adoption старого bounded run.
Отдельный Redis instance/DB15; порт/права/лимиты закрепить exact deployment-пакетом.
Не мигрировать и не удалять исходные accepted namespaces автоматически.

Один writer: локальный process lock до сетевого I/O и проверка dataset descriptor.
Инициализация выполняется один раз явно; обычный restart только resume.
Отсутствующий/чужой dataset marker, неожиданно пустой Redis или несовпавший
descriptor на resume — HOLD, не новая тихая bootstrap-история.
Долговечный descriptor вне Redis связывает stable identity с Redis marker.
Разделить journal sequence/connection generation по process instance; после
restart не переносить RAM WS coverage и не выдавать старые records за новый DATA.

## 2. STOP, HOLD и восстановление процесса

Первый минимальный deployment: обычные host-systemd MD и dedicated Redis,
`Restart=no`. Никакого внешнего бесконечного restart-loop.
Transient WS/REST recovery остаётся внутри gateway с прежними600s/backoff.

Операторский STOP: прекратить публикации, отменить upstream work, bounded join,
сохранить terminal lifecycle/exit evidence. Не выключать Redis при каждом STOP MD:
continuous data переживают MD restart. Остановку Redis выполнять отдельным
управляемым действием; автоматическую зависимость "MD stopped -> kill Redis" убрать
из нового continuous deployment, не менять старые bounded units.

Durable HOLD latch: отдельно по instrument и M1/M10, с typed reason, dataset/
instance и последним проверенным frontier; общий security latch — для группы.
Записывать crash-safely; невозможность сохранить latch — видимый service failure,
а не продолжение без evidence. HOLD не очищается обычным start/restart.
Healthy peer lanes могут продолжать; operator status обязан показывать DEGRADED.
Unknown protocol/corruption/security остаются terminal, не становятся retryable.

Новый операторский resume после HOLD — отдельное явное действие с причиной и
перепроверкой сохранённых данных, не удаление файла в ExecStartPre.
В первом срезе это STOP → inspect/revalidate → разрешённый reset конкретного latch
→ START; hot-resume worker/API управления в работающем процессе не требуется.
После неожиданного падения — inspect/reopen и управляемый запуск, без автоматической
серии новых recovery budgets. Cross-crash600s guarantee не заявлять без отдельного
доказательства; исключить его скрытый reset автоматическим supervision.

## 3. Ограниченный рост без разрушения канона

Redis: durable AOF, `appendfsync always`, `noeviction`; не переходить на DB0,
случайный MAXLEN, TTL или eviction. Проверять INFO persistence, память, диск,
checkpoint health; неизвестную metadata оставлять UNKNOWN, не0.
Предусмотреть управляемый AOF rewrite с запасом диска, без одновременных rewrite
и archive/retention; failed rewrite не скрывать. Это operational lifecycle,
не изменение принятой агрегации/CAS и не обещание power-loss proof по INFO.

Retention — один отдельный maintenance helper с отдельным ACL, не writer XDEL/
XTRIM в горячем M1/M10 пути. Удалять только полностью закрытые, проверенные EOD
сессии после fsync/seal/readback hash-проверенного bounded архива.
Сохранять current/open Plan, все unresolved candidate inputs, актуальный frontier
и минимум последнюю завершённую EOD-сессию, требуемую reopen.
Не обрезать середину активного/защищённого дневного prefix.
Перенос retention floor и удаление старого диапазона согласовать атомарно;
restart между archive и trim не должен терять данные или ослаблять validation.
Ранее опубликованные и остающиеся retained записи не переписывать.

Предлагаемые стартовые параметры для source fixtures: M1 hot7 календарных дней,
M10/Plan/EOD hot32 календарных дня, archive90 дней с явной byte quota.
Это инженерные proposals, не параметры модели и не уже разрешённые VPS-лимиты.
Protected open/last-EOD sessions имеют приоритет над возрастом. При невозможности
безопасного trim/quota/rewrite — видимый CAPACITY/HOLD, не удаление защиты.
Числа и Redis memory/disk headroom закрепить в release/deployment после измерения
синтетического заявленного объёма, без дополнительного real-provider soak.

Redis7 умеет MINID; он удаляет записи ниже floor, поэтому сам по себе не
проверяет границу сессии. Никаких Redis8-only ACKED/DELREF или upgrade ради этого.
[Redis XTRIM](https://redis.io/docs/latest/commands/xtrim/).

Логи: один отдельный journald namespace с явными size/file/retention limits,
без изменения глобальной logging policy старых сервисов и без copytruncate.
Пример кандидата: persistent journal256MiB, active file16MiB, max age7days;
учесть активный файл/rotation granularity — SystemMaxUse не жёсткий byte cap.
Критические HOLD/state — отдельные durable records, не только evictable log.
Сохранять bounded diagnostics; lifetime16 detail records не выдавать за полный
счётчик многонедельных событий. Status содержит bounded counters/last reason.
[systemd LogNamespace](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#LogNamespace=),
[journald limits](https://www.freedesktop.org/software/systemd/man/latest/journald.conf.html).

## 4. Process health, line readiness, calendar veto

Один bounded read-only status snapshot/tool, не HTTP dashboard/framework:

- process: instance/PID, starting/running/degraded/stopped/failed, status age;
- каждая M1 линия: connection/binding, resync, auth alive, last actual WS DATA,
  current recovery/HOLD/quiet/veto, generation;
- каждая M10 линия: Plan/frontier, due/accounted labels, latest confirmed
  publication, latency и HOLD отдельно от M1;
- Redis persistence/headroom, log/archive bounds и UNKNOWN fields явно.

Schedule-confirmed quiet не failure и не фиктивный свежий DATA. Старый READY
или живой PID не подтверждают текущую свежесть рыночных данных.

Protected calendar-veto policy с явными exceptional/test intervals и revision.
Проверять во время работы перед canonical M1 publication и Plan/M10 admission,
а не только в ExecStartPre. Broker Schedule не отменяет официальный запрет.
Тестовые данные не становятся production canonical; существующее повреждение
не исправляется автоматическим удалением. Истёкшее/недостоверное обязательное
clearance — HOLD. Не наследовать одноразовый start corridor/valid_until20:01 из
active execution; continuous policy согласовать отдельно.
Это не weekday-only фильтр: MD хранит все фактически допустимые сессии, включая
состоявшиеся ДСВД; модельные календари остаются в consumers.

## 5. Consumer contract — описание сейчас, не запуск

Read-only canonical M10/Plan/EOD и retention/archive floor; каждый consumer имеет
свой dataset binding, model/profile hash, checkpoint/последний stream ID и
dedup/state. MD не ожидает model ACK и не зависит от скорости/падения consumers.
Checkpoint/state должны сохраняться согласованно; после restart не повторять
модельные эффекты. Ни groups, ни runtime consumers сейчас не активировать.

`weekday-only`: предыдущая разрешённая weekday session, без ДСВД.
`DSVD-aware`: предыдущая реально состоявшаяся допустимая session с ДСВД.
Не `today-1`; отменённые28–29Nov не становятся торговыми днями. При утрате
retained контекста ниже floor — явный archive catchup/reseed/HOLD, не пропуск
checkpoint вперёд и не выдуманная предыдущая сессия.

TIMELY_LIVE: проверенная canonical publication и фактическая доставка/допуск
consumer в исходный budget до close+2000ms; history/replay/backfill не LIVE.
Сохранить реальные producer/consumer времена; WS proof сам по себе не означает
timely, REST proof сам по себе не заменяет time/provenance admission.
11/60 поздних M10 последнего run — recovery/context, не свежие торговые сигналы.
Не добавлять новое окно ожидания и не ослаблять2s.

В текущем Slot сохранён checked_at (до completion), а confirmed_at — в журнале.
До operational consumer binding определить durable post-readback publication
receipt и recovery при отсутствии receipt: checked_at не заменяет confirmed_at,
старое время после restart не mintится. Это acceptance condition будущего bridge,
не причина сейчас менять канонический payload или запускать consumers.

## 6. Короткий путь и целевые gates

Один source package, две внутренние итерации, без промежуточных однотипных soak:

1. Lifecycle core: explicit continuous/legacy bounded compatibility, stable
   dataset/instance/fencing, resume validation, durable HOLD и bounded STOP,
   process/per-lane status, runtime exceptional calendar veto.
2. Operations envelope: bounded logging/storage/maintenance, units/operator
   procedures, retention floor и consumer contract; один aggregate source gate.

Этот proposal — рабочая спецификация, не обязательный дополнительный design-review
цикл. Следующий инженерный handoff — один законченный source package обеих частей.

Минимальные реальные Rust/Redis regression scenarios:

1. Continuous переживает24h виртуального времени без finite expiry; bounded
   mode и строгий invalid/ambiguous config admission сохранены.
2. STOP во время connect/auth/resync/candidate retry: cancel/join и bounded exit.
3. Exact resume после normal STOP и kill: M1/M10/Plan/frontier byte/hash checks,
   reply-loss/idempotency; старые данные не становятся fresh WS.
4. Второй writer, чужой/missing dataset marker, неожиданно пустой Redis — отказ.
5. Corruption/unknown protocol/security/recovery exhausted: durable HOLD остаётся
   через restart; healthy peers работают, status DEGRADED, autorestart отсутствует.
6. Исходные600s и heartbeat/backoff/protocol regressions без ослаблений.
7. Переходы session/EOD/quiet/next session и restart при открытом/закрытом Plan.
8. Veto начинается при уже работающем процессе: запрещённые M1/M10 не публикуются;
   unknown policy/phase не превращается в "ожидаемый quiet".
9. Retention: open/last-EOD/pending защищены; archived ranges verified; crash/reply
   loss до/после floor/trim, reopen/strict CAS после maintenance сохраняются.
10. Quota/disk/rewrite failure, log rotation и UNKNOWN telemetry не дают ложный
    health PASS и не затрагивают DB0/старые namespaces.
11. Consumer fixtures: независимые offsets/profile calendar, Friday→Monday с/без
    состоявшейся Sunday DSVD, отменённые дни, floor gap; без operational consumer.
12. Publication/receipt/consumer boundary ровно2s и за2s: late не становится LIVE;
    checked_at<=2s при confirmed/delivery>2s не проходит.

После SOURCE ACCEPT: один exact Linux release; target native lifecycle checks
только изменённых surface, не общий повтор всех старых кампаний. После release
отдельный execution/deployment acceptance и разрешение владельца. Затем согласованное
наблюдение уже постоянного MD с реальным STOP/restart/EOD/night, без автоматической
серии предварительных soak. Первый shadow consumer — отдельный следующий допуск.

Definition of done текущей реализации: continuous source/units/maintenance готовы,
target gates PASS, consumer contract сформулирован, review ZIP immutable;
VPS не изменён и operational activation/models/orders всё ещё CLOSED.
