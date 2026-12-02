# Continuous MD v1: source-only operations envelope

02.12.2026. Не deployment acceptance и не разрешение установки. Все файлы здесь —
шаблоны для следующего exact Linux release/deployment-пакета. Сейчас ничего не
устанавливается, systemctl/FINAM/VPS не вызываются.

Focused R1 overrides: `docs/stage-8/finam-md-continuous-focused-r1-20261202.md`.
Continuous write/rebind/STOP защищены identity/known-tail/epoch fence. Live policy
file replace — proposal до effective revision/hash receipt; acceptance сериализуется
с mutation, expiry проверяется в Lua. M1 retirement требует positive EOD каждого
дня и sealed EOD+Slot archive v2. Unqualified R0 metadata/archive v1 не мигрируются.

## Идентичность и запуск

Schema2 требует `continuous.mode=continuous`, `m10=true`, DB15 и отсутствие
`run_for_seconds`. Schema1 сохраняет finite1..86400s; null/0/отсутствие duration
не включает бессрочный режим. Новый dataset, например `continuous-v1`, использует
`finam_md_v1:continuous-v1:*` в новом dedicated Redis, не DB15 старого instance.
Не усыновлять bounded namespaces и не копировать старые attempt/descriptor.

В exact приватном config нужны account binding и secret_file, readonly FINAM auth
по принятому компоненту, loopback Redis URL с отдельным ACL user, UID999/GID996,
абсолютные protected state_dir/calendar_policy_file. Redis URL и account не печатать.
Directory state0700, private config/secret/policy0600 принадлежат UID999. Все ancestors
root/UID999, без group/world write и symlinks. State, Redis/AOF и root exit evidence
имеют отдельные каталоги. Идентичность dataset включает state path, порт/DB,
инструменты и hash account; resource tunings не меняют канон.

Только после отдельной приёмки: один явный `finam-md-gateway init <private-config>`
под UID999. Обычный `run` никогда не создаёт новую историю при исчезнувшем Redis
marker. Shared flock удерживается до завершения STOP/readback; init/run/restart/
acknowledge/maintain/rewrite/export используют один writer.lock, не удалять его.
Для continuous на одном host это process/file fencing, не distributed leader election.

Units: Restart=no. MD STOP не выключает Redis. Requires задаёт startup dependency,
а не бесконечный restart-loop; потеря Redis видна в ресурсной телеметрии, canonical
paths и recovery. INFO probe не вводит новый короткий outage timeout: исходный
Recovery600s используется и для unresolved resource probe. Backoff/heartbeat MD
не меняются. Параметры памяти, loopback port, Redis ACL и exact paths требуют
target measurements/проверки перед deployment; значения не разрешены этим README.

Redis7: AOF=yes, appendfsync=always, noeviction, auto rewrite disabled. Runtime
перепроверяет CONFIG GET этих параметров и INFO. Default ACL user выключить.
State и Redis dir должны находиться на одной filesystem (st_dev), что проверяется
через CONFIG GET dir и metadata, иначе disk reserve не подтверждён и будет HOLD.
Сам dir в публичную resource telemetry не включается. Раздельные storage mounts
не поддерживаются этим минимальным deployment-контрактом.
Writer ACL ограничить `~finam_md_v1:continuous-v1:*`, SELECT15 в config; нужны
connect/SELECT/PING, INFO, CONFIG|GET, TYPE/TIME, GET/SET, XRANGE/XREVRANGE/XADD, EVAL/EVALSHA,
SCRIPT|LOAD для существующего CAS; MULTI/EXEC для fixed STOP tail readback. Exact
Redis7 ACL проверяются positive/negative native tests, не broad +@all. Горячему
writer не давать XTRIM/XDEL/DEL, FLUSH*, CONFIG|SET, ACL. Maintenance отдельный приватный URL/user того же instance
и binding: нужные read/script/SET плюс XTRIM; rewrite отдельно BGREWRITEAOF.
Не давать FINAM credential maintenance-процессу. Redis ACL не является DB-specific:
изоляцию обеспечивает dedicated instance + key patterns + проверка DB15, не DB0.

## STOP и resume

Операторский SIGINT/SIGTERM: cancel upstream → bounded join5s → ограниченный tail
readback → fsync terminal attempt. Full retained validation выполняется при reopen.
Host systemd сохраняет KillMode=control-group и TimeoutStopSec=15s; SIGKILL не
превращается в чистый STOP. Root ExecStopPost отдельно пишет systemd outcome и
physical containment, forced main kill и UNKNOWN для других forced actions.
Это не доказательство fsync приложения и не новый hard-deadline PASS.
Прежние bounded predicates и старый hard_deadline_proven=false не меняются.

После crash остаётся OPENING/RUNNING, даже если holds.json нет. Обычный restart
отклоняется. После integrity/security/protocol/recovery exhaustion HOLD долговечен
по lane или global. Healthy lanes могут жить; Restart=no не сбрасывает budgets.

Read-only `status <private-config>` не берёт writer lock и не обращается к FINAM/
Redis. Это snapshot, не fresh server validation. Process identity проверяется
по Linux boot-id/start-ticks; на иных ОС process_alive=null, не выдуманный PASS.
PID, свежесть snapshot, M1 transport/auth/actual DATA, M10 accounting, Schedule quiet,
veto, persistence и HOLD показываются раздельно. Consumers/models readiness=false.

Явный resume: STOP → status/evidence → владелец подтверждает причины → private
`operator-approval.json` в том же sealed envelope (`binding`, SHA canonical JSON body,
`body`) по шаблону из status → `acknowledge <private-config>` → отдельный START.
Пустую/неизменённую reason placeholder не принимать. Approval привязан к текущим
attempt/holds hashes, selective clear, употребляется один раз. Команда перепроверяет
весь retained canon и не ремонтирует corruption. Interrupted ACK/rewrite/maintenance
не является clean success; pending intent блокирует run до явного завершения.

## Хранение и ручное обслуживание

Нет auto trim/TTL/MAXLEN/eviction. Для первого deployment допустима ручная retention
при достаточном запасе. Начальные tests: M1 hot7d, M10/Plan/EOD hot32d, archive90d.
Это календарный возраст данных, не профиль стратегии и не final memory limits.

`maintain <private-maintenance-config>` при STOP под тем же lock: full validation,
защита open Plan/unresolved inputs, last M1 tail и last EOD; bounded archive одного
старого дня каждой lane; fsync/seal/readback; durable intent; Lua floor + exact
MINID retirement; strict reread/EOD/reopen. M1 и M10 могут иметь разные floors.
Сохранённые M10 содержат исходные proof/M1, EOD не зависит от повторного наличия
уже архивированной hot M1. Canonical CAS в `m10/store/commit.rs` не меняется.

Lua isolation не rollback. Pending replay сверяет оставшиеся retired rows буквально
с pinned архивом, guards frontier, завершает только принятый диапазон и валидирует
оставшийся canon. Не переводит весь CanonicalIntegrity в retryable. ACL отказ до trim,
lost reply/crash после изменения части данных не даёт ложного completion.

`rewrite <private-rewrite-config>` — отдельная явная операция под тем же lock,
не совместима с pending retention. Проверяет запас минимум2*AOF + reserve, запускает
или дожидается rewrite, проверяет INFO result и неизменность canonical tails.
Pending rewrite блокирует run; повтор команды — отдельное операторское действие,
а не автоматическая серия. Rewrite timeout120s — только stopped maintenance, не MD
recovery budget. INFO не является proof внезапного power loss или latency fork/RSS.

`export <private-config> YYYY-MM-DD` при STOP: только один MSK day, public original
M1/M10/Plan/EOD payload/hash + floors; лимит64MiB payload/128MiB envelope, fsync,
immutable file name, no credentials/config/AOF. Floor gap явно не full history.
Повтор имени отвергается. Existing artifacts не перезаписываются.

Архивы и exports offload/prune после90d — ручная процедура владельца: STOP, взять
тот же flock, проверить archive hash и verified external copy, fsync target, только
после этого явно разрешённое удаление конкретных архивных файлов. Автопрун/планировщик
не реализуются. Параметр archive_days сообщает срок обслуживания, не даёт скрытого
права удаления. State/archive/export/crash staging вместе имеют byte quota и4096
entry cap; shortage → видимый HOLD/unclean marker, не deletion protected prefix.
Root exit receipts отдельно ограничены16MiB/4096 files; требуется managed offload.

Логи: isolated journald namespace256MiB, файл16MiB, возраст7d, учитывать active-file
granularity и ratelimit. Это template policy, не проверенная сейчас native rotation.
Durable HOLD/attempt/status не зависят от сохранности старого journal. Полные counters
живут в bounded status, detail caps не выдаются за полную многонедельную трассу.

## Exceptional calendar

Private policy v1: dataset_id, monotonic revision, actual valid_from/until и до64
официальных windows. Rollback и изменение содержимого той же revision запрещены,
включая restart. Обновлять protected policy атомарным replace, не rewrite in place.
Это manual maintained clearance с явным сроком, не автоматический MOEX scraper.

Обычный Schedule quiet сохраняет подключение. `publication_veto` исключает overlapping
M1/Plan/M10 из production канона; если затронут обязательный slot уже открытого Plan,
M10 останавливается CalendarVeto без фальшивого EOD/синтеза. Снятие такого HOLD требует
отдельного разбора session, автоматического пропуска нет. `disconnect` закрывает
все подключения штатным STOP и блокирует новые подключения в период запрета.
Это важнее наличия WS frames/broker Schedule. Invalid/expired policy → HOLD.

Ни timing агрегации, ни recovery600s, ни стратегии/riskgate/order layer не меняются.
Operational consumers пока отсутствуют. Следующий этап только после SOURCE ACCEPT:
exact Linux release → deployment acceptance → отдельное разрешение → наблюдение
постоянного MD, а не серия одинаковых предварительных soak.
