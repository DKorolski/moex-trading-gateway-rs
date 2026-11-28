FINAM MD-only EOD / overnight — SOURCE CANDIDATE R0, 28.11.2026

Основание: RESULT ACCEPT R1 (27Nov) и SCOPE ACCEPT MD-only EOD/overnight от28Nov.
Это узкая новая обвязка, НЕ изменение принятого R0/R1 и НЕ execution authority.
Rust bb6ccc96690e09d50897a2a55ccd4b36feaece3d / ELF
4f02d2ebdfcb5c86190af1e445dbc26017d1727f48d54d06f1ae310b886906e6 неизменны.
Принятый exit_witness.py, service_gate.py, auth_calendar.py и clock_probe.py
перенесены побайтно. Recovery limits/backoff gateway не менялись. Моделей нет.

Новый source namespace md-gateway-overnight-source-r0 намеренно НЕ готов к запуску:
template_only=true, execution_dates_configured=false, start corridor=null.
86400s в template — capacity boundary для проверки, не выбранная длина/дата прогона.
date_admission отказывает до внешних действий. Все approval example flags=false.
Для exact execution нужны fresh actual Schedule, configured corridor/duration,
новый уникальный run_id и protected baseline, включающий consumed R0/R1, exact
manifest/review и отдельное разрешение оператора. Retargeting — public data config,
а не модификация принятых source files/старых таймеров.

1. Календарь
readiness.phase_plan проверяет response/raw/hash/request/receive/symbol/size и
известные фазы всех3 инструментов на весь[T,H]. Trading/auction/quiet(CLOSED или
CLEARING) разрешены как разные фазы; unknown gap/overlap/тип/субсекундные границы
не подменяются тишиной. Старт внутри active phase; предыдущий terminal M10/EOD,
ночной quiet через MSK-midnight и минимум60 или120min после следующего actual
TRADING должны помещаться ДО normal STOP. Это НЕ admission Rust Plan.
Rust по-прежнему самостоятельно получает Schedule, создаёт Plan/EOD и resync.
Ночные transport errors не перекрашиваются в успех: source ceiling/HOLD сохранён.

2. Duration и STOP
Один явный duration_seconds от7200 до86400s (Rust<=24h). Все consumers используют
его: config, units RuntimeMaxSec, frozen T/H, analysis config receipt. Даты не
расширяются автоматически. Prepare=T-60s, start[T,T+60s), normalSTOP=H-30s,
независимый Redis normal-stop dispatch=H-15s, emergency=H-5s, finish=H.
Guards-first, consumed attempt, no retry/adoption, root/cap0/NNP1 durable receipts
и отдельные pre-H full-subtree/no-job witnesses сохранены.

В normal STOP Redis worker fork-нут ДО MD stop и exporter. Он ждёт фиксированный
монотонный H-15s, затем останавливает Redis независимо от успеха/зависания MD или
выгрузки. Это явное новое staged STOP geometry, а не ожидание export completion.
MD имеет<=10s; snapshot child получает min(12s, время до Redis dispatch-0.5s).
Завершение/ошибка child не двигает Redis dispatch/H. Root controller timeout30s.
Ошибки выгрузки => snapshot-HOLD/PARTIAL, не блокировка containment и не продление.
Emergency/finish не полагаются на normal exporter и не дают forced credit.
Эта новая координация ещё требует отдельной native Linux/systemd квалификации.

3. Snapshot
После доказанного empty MD writer — read-only XRANGE pages по16 rows с exclusive
cursor и закреплёнными tail/count/frontier. Проверяются порядок, отсутствие потери
страницы/повтора, неизменность XLEN/tail/frontier при readback, byte/row/time bounds.
Bounds: m1<=4096, m10<=512, sessions<=8 на инструмент; page wire<=8MiB,
payload<=256KiB, artifact<=256MiB. Для <=24h учитываются bootstrap и2 civil days.
Это новые явные limits, не неограниченная выгрузка и не truncation-as-success.
Source M1/M10 streams и AOF не переписываются/не trim-ятся.
Root-fsynced snapshot связывает MD empty witness SHA; rename + parent fsync.
Экспорт public result ограничен384MiB aggregate,64MiB прочие файлы,256MiB snapshot.
Private inputs/ACL/passwords/secret/AOF по-прежнему не входят в export whitelist.
Полное evidence на худшей границе может не уместиться в один reviewer ZIP32MiB:
при необходимости передаётся отдельными hashed public частями, не обрезается.

4. Диагностика
soak_analysis сохраняет per-lane/per-phase OBSERVED/PARTIAL, terminal REST + exact
Plan/EOD inventory hashes, next-day Plan/M1/M10, known quiet vs unknown, fingerprints,
M1/M10 source mix/revisions и INFO resource evidence. Нет модели или ордеров.
Reconnect OBSERVED требует именно loss -> attempt -> rebound -> resync -> READY ->
retained WS progress той же generation; без разрыва NOT_EXERCISED. Это diagnostics,
не изменение production recovery. 2s model SLA/ALOR parity/full-day credit не выдаём.
Runtime phase/resource sampling cadence и actual calendar будут закреплены в
следующем exact execution package; здесь нет скрытого observer/timer на VPS.

Проверки: python3 -B -m unittest discover -p 'test_*.py' -v
Все provider/manager calls под mocks. Mock READY_ONE_CHAIN_ARMED в test log не
означает реальную установку или arming. Локальный Redis fixture использует Unix
socket/port0/tempdir, dummy account-free payloads и reader ACL; удаляется после
проверки. Это Redis8 на macOS, НЕ Linux Redis7/native/systemd квалификация.
Большой transport fixture >16MiB не выдаётся за семантически принятую биржевую
историю. Отдельный golden replay197M1/246M10 из R1 проверяет Rust-compatible hashes.
Оригинальные95 baseline tests остаются в старом каталоге и не менялись.

Ссылки на первичный контракт пагинации (exclusive XRANGE, Redis>=6.2):
https://redis.io/docs/latest/commands/xrange/
Никаких новых Rust builds, VPS/FINAM calls, установки, activation, cleanup, main
push/merge в этом source slice нет. Следующий шаг — SOURCE REVIEW, затем native
qualification изменённых units/STOP/export, потом exact-date execution proposal.
