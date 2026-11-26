# FINAM MD-only: sparse M10, session и EOD — source review

26.11.2026. Accepted baseline: dc215abcf57b119d7b58a0495b0ba561b25feac2.
Новые MD-only commits — единый НЕ принятый source-срез; прежние локальные
M1 increments не объявляются independently accepted baseline.
VPS/P0/DB0/модели/ордера не менялись; установка и запуск не разрешаются этим документом.

## Композиция

M1 pump и opt-in M10 task — отдельные задачи supervisor с общим проверенным auth,
но разными data/cursors/coverage. Config m10 по умолчанию false.
M10 task не вызывает модель и не блокирует pump своим REST.
Calendar/M10 failure останавливает только проекцию; M1 может переподключаться.
Общий итог при этом non-PASS/exit1, а не скрытый успех. Shared security/clock
failure по-прежнему останавливает группу.

| Redis suffix | Содержание |
| --- | --- |
| :m1 | Существующий immutable as-observed M1 stream |
| :m10 | Slot: настоящая свеча либо подтверждённый пустой диапазон |
| :sessions | Retained Plan и EOD_ACCOUNTED, независимые от модели |

Только явно выбранные loopback DB1–15/new namespace. Persistence/server restart
ещё требуют deployment-проверки. Нет trimming/deletion/consumer/order dispatch.

## Schedule и границы

Additive fixed-origin GET-only Schedule method сохраняет raw/hash,
request/receipt/status/completeness/declared length. Body64KiB, outer timeout5s.
Нет нового URL override; токены не сохраняются; прежние GET routes не меняются.

Инвентарь M10 выводится из Trading/Auction окон raw Schedule, включая торговые
выходные/короткие сессии. Нет модельных 07:00, weekday/warmup/anchors/frozen context.
Clearing/Closed не становятся свечами. Unknown/overlap/непокрытые границы/stale
metadata не принимаются. Schedule refresh15мин.

Plan сохраняется ДО первого M10. Известный изменившийся инвентарь не переписывается.
Исторический Plan можно завершить по исходному snapshot, если новый Schedule
уже не содержит вчера: исходные времена не сдвигаются. Это не Live evidence.
EOD относится только к конкретному дню, не объявляет неизвестные дни между
запусками закрытыми. Следующий Plan имеет собственный day ID, старые slots не сбрасываются.

## Sparse authority и provenance

Используется существующая broker_core::canonical_m1::aggregate_m1_window.
Границы [label,label+10min) фиксированы: open первой фактической M1,
high/low имеющихся, close последней, Decimal volume — сумма.
Missing first/last M1 не сдвигают label; пропуски не заполняются.

WS authority требует той же generation, полного окна ПОСЛЕ DATA binding
и M1 Redis flush/readback до coverage watermark. Полное покрытие начинается
не раньше СЛЕДУЮЩЕЙ минуты после binding; при reconnect/STOP очищается.
Первого DATA/живого процесса недостаточно. Heartbeat независим от REST.

Начало/разрыв покрытия и terminal M10 требуют admitted REST snapshot.
Он хранится в slot с фактическими M1 и точной provenance. Исторические M1
сохраняются здесь, НЕ вставляются задним числом в продвинутый :m1.
REST не выдаётся за WS и не изменяет старые M1.
Пропавшая известная M1 блокирует affected lane; price revision до первого M10
явно диагностируется. Допустимый WS не ждёт периодического price audit;
нового периодического audit scheduler в этом срезе нет.

Close+1s — as-observed cutoff, НЕ гарантия отсутствия будущих правок брокера.
Late WS M1 и conflicting redelivery имеют отдельные diagnostics.
Старый M10 не переписывается. Будущий consumer имеет свой freshness/parity gate.

## Пустой slot и EOD

Пустой slot — только bar=null с admitted явным REST bars=[].
Это НЕ свеча с нулевыми OHLC/volume; он не может стереть известную M1.
Это MD accounting policy, НЕ ослабление принятого model-input contract:
consumer отдельно проверяет требуемые ему labels и непустые бары.

Terminal всегда REST-backed. Перед EOD все required slots перечитываются,
проверяются с Plan, M1/proofs и exact inventory/digest ДО append и после readback.
Timer сам EOD не создаёт. complete_bars=false сохраняет список пустых окон.
EOD_ACCOUNTED — учёт диапазона на момент snapshots, НЕ MODEL_READY/PARITY_PASS
и не гарантия отсутствия последующих provider revisions.

Stable IDs/dedup/readback сохраняют исходные payload/proof/timestamps.
Plan/EOD используют sequence0/1 одного day ID, Lua сравнивает обе части ID.
Admission time дополнительно сохраняется в точном DateTime: HTTP receipt не
округляется/сдвигается ради freshness.

## Проверки и достаточный остаток

Команда: python3 -B scripts/test_finam_md_gateway_local.py --output /absolute/new/evidence

Sparse math/bitmap, границы/пустые/повреждённые данные, calendar identity/unknown/
overlap/выходные, retained prefix/invalid EOD; фактический SIGKILL между M10 →
новый PID → remaining slots → terminal REST → EOD; Calendar HOLD → продолжающийся
M1 reconnect. Старые M1 gates, STOP/auth и known-M1 protection сохраняются.
Все HTTP/WS данные — fixtures, Redis настоящий временный; FINAM/VPS не используются.
Два child helper не считаются самостоятельными gates.

Прошу один source review ВСЕГО MD diff от accepted baseline: coverage/finality,
mandatory recovery/known-M1, Redis boundary/restore, empty-vs-bar/EOD,
auth/STOP и изоляция M1/M10. Accepted history не переаудировать без регрессии.
Затем Linux/credentials/systemd qualification и согласованный изолированный
real FINAM smoke/soak с тремя инструментами, реальной auth rotation,
reconnect/resync, process restart и EOD. Реальная latency/WS M10 continuity,
power-loss, все IO crash frontiers и model parity fixtures НЕ доказаны.
Не требовать20 сессий до первого consumer и не добавлять recovery framework.
