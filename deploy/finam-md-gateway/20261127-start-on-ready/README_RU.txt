FINAM MD-only START-ON-READY — 27.11.2026, R0

Это НОВОЕ execution proposal, НЕ разрешение установки/запуска. Старые exact-date
пакеты 26 ноября EXPIRED / DO NOT ARM, их байты и история не изменены. Принятые
source/release bb6ccc96690e09d50897a2a55ccd4b36feaece3d сохраняются.
ELF SHA-256 4f02d2ebdfcb5c86190af1e445dbc26017d1727f48d54d06f1ae310b886906e6
совпадает с принятым Linux release; Rust/Cargo/стратегия/CI не менялись.

Scope: IMOEXF@RTSX, USDRUBF@RTSX, RIZ6@RTSX; M1/M10 gateway -> отдельный Redis.
Моделей, quotes, paper executions, real orders, broker dispatch, DB0 нет.
Один START; без автоматических retries/rearm/adoption/переноса на другой день.

После приёмки ЭТОГО пакета и отдельного operator approval exact manifest:
1. Root staging: verify_package.py; внешний root0600 approval. Образец содержит
   только false. install копирует immutable package в новый каталог и создаёт
   service units; ничего не включает и не запускает. Проверяет protected state.
2. arm сначала потребляет единственную попытку, затем делает МЕДЛЕННЫЕ проверки:
   ABI/users/disk/memory/clock, protected baseline, действующий readonly/account/
   фактический expiry, fresh Schedule трёх инструментов, свободный порт.
   Создаёт private tmpfs inputs, ACL/default off и проверяет production check-config
   под UID999. Повторяет protected check. Ни Redis, ни gateway ещё не запускаются.
3. Только после успешной readiness фиксирует T = ceil_to_minute(now+120s), то есть
   ближайшие 2–3 минуты, и неизменяемый H=T+45min. Точный день — 27 ноября МСК;
   последний T=23:00 МСК (последняя readiness не позже 22:58). Это НЕ резервирование
   будущей сессии: свежий Schedule должен покрывать весь [T,H] для всех трёх
   инструментов без clearing/closed/gap. Нет достаточного интервала — HOLD до START.
   Window check — не production M10 Plan admission; runtime M10 lane может HOLD.
4. Сохраняет actual ready/timing/stop-policy + hashes, пишет exact UTC timer units.
   Сначала включает независимые STOP/emergency/finish, проверяет их; prepare timer
   включает ПОСЛЕДНИМ. Если guards не готовы до T-60s — отказ, без START и повторов.
5. T-60s: короткая LOCAL-only prepare: receipt/hash/boot/age/expiry, guards/port;
   один gated Redis START, empty exact namespace. В [T,T+60s) один gated MD START.
   Никаких HTTP/auth/Schedule/NTP/full-host probes в этой короткой фазе. Ready age
   <=5min, Schedule age при freeze <=120s, фактический auth expiry >now+120s.
   Auth lifecycle самого принятого ELF остаётся действующим во время работы.
6. Штатный STOP T+44m30s: SIGINT MD, bounded subtree check, snapshot, Redis stop.
   Emergency T+44m55s: независимая проверка/containment. H=T+45m: finish/evidence.
   Timer AccuracySec=1us, RandomizedDelaySec=0, Persistent=false, Restart=no.
   Эти настройки — разрешение scheduling, не гарантия точности ОС при зависании.
   Deadline после START не меняется; RuntimeMaxSec — только резерв.

Сохранённые R1 границы: final caller fence и in-unit gate после медленных checks,
exclusive wall+mono/boot window, own intent/job/invocation, lost StartUnit reply ->
revoke/no retry, pending job с PID0 не terminal. Поздний собственный invocation
остаётся stoppable, но не получает qualification. Abort/emergency independently
обслуживают MD/Redis с absolute remaining budget; сбой logging не блокирует второй
ресурс. Forced intent/tmpfs latch до SIGKILL; неизвестный исход/потеря receipt/HOLD
не дают PASS. Для bounded credit нужен pre-H empty subtree + no-job witness,
совпадающий boot/unit/invocation/owner и actual exit. Post-H rescue credit не даёт.
При зависшем kernel/manager физическая остановка не гарантируется: HOLD/unproven.

Новый run_id md-gateway-20261127-r0. Разрешаемые при будущей установке ресурсы:
/opt/finam-md-gateway/md-gateway-20261127-r0
/var/lib/finam-md-gateway/md-gateway-20261127-r0
/run/finam-md-gateway/md-gateway-20261127-r0
/etc/finam-md-gateway/approvals/md-gateway-20261127-r0.json
и только finam-md-gateway-20261127-r0-* units. Отдельная Redis instance loopback
17379, DB15, собственный AOF(always)/noeviction128MB/data dir, не DB15 старого Redis.
Host Redis7.0.15 hash/UID103/GID106 закреплены. Gateway existing UID999/GID996,
без capabilities. Shared UID999 — доверенные legacy peers, НЕ malicious same-UID
изоляция. P0/прежние units/users/groups/Redis не меняем; никаких apt/cron/Docker
privileges/нового permission framework в execution.

Свежий read-only preflight 27 ноября сохранён с исходными временами/raw hashes:
host/clock/readonly exact account/permissions/три Schedule; protected before==after.
Ни одного remote write/service action/WS/Redis START. FINAM auth POST sessions/
details и Schedule GET были, access token/секрет/account_id в evidence не сохранены.
Reference auth может уже истечь к review — это evidence сбора, не допуск к START.
Runtime arm обязан получить НОВЫЙ receipt. reference/retained-20261126 — исходные
старые snapshots, не переименованные свежие данные. Их timestamps не менялись.

Recovery labels: TRANSPORT_LOST доказывает только loss; отдельно показываются
attempt, new subscription rebound, READY и новая M1 canonical publication с
post-readback clock/retained WS того же connection_generation. Только полный цикл
получает RECOVERY_OBSERVED; следующая незакрытая потеря сбрасывает итоговый флаг.
Без естественного разрыва — NOT_EXERCISED, не требуем искусственного reconnect.
REST context/M10 publication не выдаются за WS M1 recovery. m10_timely_rest означает
checked_at внутри наблюдаемого окна, НЕ SLA 2s. Начальный REST bootstrap30m и WS
за пределами фактического окна остаются context, не live/model readiness credit.

Qualification: offline procedure tests + network-none Linux/amd64 unit syntax.
Это НЕ native lifecycle нового host wrapper и НЕ FINAM operational smoke. Точный
лог/число tests/SHA pins — evidence/qualification.json и tested-sources.json.
Все сообщения ARMED в unit-test log синтетические, manager/provider под mocks.
Нет EOD/full-day/10-session/model/ALOR parity credit. После review и отдельного
разрешения — один bounded smoke; затем по результату отдельный EOD/overnight soak.

collect_result.py экспортирует только whitelist public files/market streams/stop
receipts. Private /run, Redis ACL/password/config/secret и AOF исключены. Историю
не удалять. Log-view: python3 -B reference/finam_md_log_view.py gateway.jsonl --tail 60.
unit-previews — пример, НЕ ready-to-install календарь для обхода arm.
