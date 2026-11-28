FINAM MD-only EOD / overnight — SOURCE CORRECTION CANDIDATE R1, 28.11.2026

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
Reconnect OBSERVED требует loss -> same-generation attempt -> {rebound,resync}
в любом порядке -> READY -> retained WS progress. Milestones/failed attempts
хранятся отдельно по generation; без разрыва NOT_EXERCISED. Это diagnostics,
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

Узкая коррекция по SOURCE REVIEW e110b7f4
OVERNIGHT-R0-1: сравнивается весь next-day Plan prefix, due к min(process exit,
snapshot capture), с earliest Rust admission close+1000ms. Это boundary accounting,
не2s SLA: delayed checked_at принимается до cutoff. Missing due M10 => PARTIAL
только конкретного lane; REST-confirmed empty тоже accounted, M1 не синтезируются.
DATA-return, duration и last progress telemetry отражены отдельно; первый EOD
и результаты здоровых lanes не стираются. Positive fixture теперь действительно
содержит весь due prefix, а не прежние8 ранних slots.
OVERNIGHT-R0-2: resync до bind и bind до resync равноправны; attempt нельзя брать
из другого generation, progress до READY/REST-only не даёт recovery credit.
OVERNIGHT-R0-3: после snapshot rename+parent fsync child сохраняет worker receipt
с SHA файла/MD witness. Parent join exit0 -> отдельный root0600 completion receipt,
его bounded fsync/reread ДО Redis dispatch -> snapshot_saved=True в stop receipt.
Final analyzer требует всю цепочку, точные bytes/hash/timing/worker identity и
отсутствие snapshot-HOLD. Видимый файл, worker receipt без exit0, timeout/late или
неполная final validation не дают complete credit. Available snapshot остаётся
для diagnosis. Safety/Redis STOP budgets и geometry не менялись из-за этих ошибок.
Public export whitelist включает snapshot-worker.json и snapshot-completion.json.
OVERNIGHT-R0-4/P2: каждая M1 внутри slot обязана иметь positive interval overlap
с Trading/Auction exact retained Plan calendar. Частичная auction minute допустима;
phase taxonomy считает overlap и отдельно mixed/fully-contained, не целиком quiet
по одной open label. Counts разных phases для mixed minutes не аддитивны.

Добавлены paired counterexamples и local fork/fsync negative boundaries после
rename, до/после worker receipt, до exit0 и при неуспехе parent completion record.
Локальные filesystem/fork tests используют dummy data и mocked root ownership;
они НЕ закрывают native Linux/systemd qualification из независимого review.

Диагностическое дополнение после NATIVE ACCEPT 0d8f6bf0 (28.11.2026)
При отсутствующем/нечитаемом snapshot: SNAPSHOT_UNAVAILABLE и null вместо
inventory-dependent счётчиков/phase fields; это неизвестные данные, не observed0.
Lifecycle/auth/exit/containment facts сохраняются. Recovery log milestones видны,
но retained canonical progress без snapshot не засчитывается и не объявляется
доказанным провалом. Итог остаётся HOLD_OR_PARTIAL/export_complete=false.
Readable, но unsealed snapshot по-прежнему доступен для diagnostics без full credit.
Дополнение не меняет STOP/transport/recovery policy, Rust/ELF или budgets.
Missing/corrupt fixture и paired replay достаточны; новый native round не нужен.

Уточнение замера принятой native-квалификации: 2032.229ms — интервал от запуска
snapshot child до observed_mono_us, снятого ПЕРЕД финальным parent receipt record.
Он НЕ включает последующие parent fsync/trusted reread. Их успешность отдельно
подтверждена snapshot_saved=true, receipt/readback и проверкой absolute budget.
Native ACCEPT и все исходные evidence/артефакты 0d8f6bf0 не переписываются.

Коррекция EXE-CALENDAR-1 / EXE-TELEMETRY-1 после EXECUTION HOLD 28.11.2026
FINAM positive Schedule недостаточен: MOEX официально отменила production торги
28-29 ноября и предупредила о тестовых данных (https://www.moex.com/n106295,
https://www.moex.com/n106303). Старый ZIP остаётся неизменённым DO NOT ARM.
official_calendar.py проверяет pinned structured declaration (URL/publication/
verification time/market scope/excluded dates); raw HTML не выдаётся за сохранённый.
Нет scraping/HTTP в start path. Обходной допуск по broker Schedule запрещён.
Veto действует до authority/provider/mutations в direct install/arm/prepare и
operator_chain. STOP/emergency/finish остаются доступны, veto их не блокирует.
Математические timing()/phase_plan() сами по себе не являются calendar admission.
30 ноября — лишь условный кандидат: declaration.resumption=PENDING, поэтому
install/arm закрыты даже при выставленных внешних approval flags. Подтверждение
MOEX, отсутствие новых запретов и реальная production availability проверяются
30 ноября; новые receipt/hash требуют финального exact package/review/authority.
Нельзя автоматически ждать другой даты, править raw Schedule либо загружать
тестовые бары 28-29 ноября в production/shadow seed. Старые контуры не меняем.

AOF telemetry использует bounded os.scandir + metadata, не подавляющий denial
rglob. Нет доступа/каталог пропал/scan cap/особый file type => null/scan_complete
false; только доступный полностью пустой каталог даёт доказанный0. Redis0700,
UID/GID, observer cap0/NNP1 и unit privileges не расширяются. Никакого чтения
AOF contents или owner-size helper не добавлено. Реальная local Linux cap0
regression воспроизводит старый false0 на17-byte fixture, новый результат unknown;
это не VPS/systemd/native qualification. Provider/production/Rust не изменены.
