# FINAM/MOEX — система и состояние на 13.12.2026

[К индексу и точным веткам](README_RU.md) · [Критерии до micro-live](ROAD_TO_MICRO_LIVE_RU.md)

## Устройство системы

Цель — перенести проверенную семантику ALOR-моделей на FINAM, не связывая жизнь рыночного источника с жизнью стратегии. ALOR — эксплуатационный и численный reference, не источник разрешений, не поставщик идентификаторов FINAM и не доказательство одинаковой ликвидности или fill economics.

```text
FINAM read-only: BARS WS + проверенный REST/Schedule
   → независимые линии M1 и M10 в finam-md-gateway
   → выделенный Redis/AOF: canonical M1/M10, Plan, EOD, frontier
   → read-only IMOEXF reference → SQLite checkpoint/state/dedup → виртуальные сделки

Дальше, отдельно: post-readback receipt → timing shadow (без ордеров)
                                         → отдельный no-send/execution gate
```

| Где смотреть | Что проверять |
|---|---|
| [broker-finam](https://github.com/DKorolski/moex-trading-gateway-rs/tree/2f4a1083b760d494a3a990dfdf8c7954a3024a57/crates/broker-finam) | Auth/account/readonly, точные instrument bindings, validation REST/WS. |
| [finam-md-gateway](https://github.com/DKorolski/moex-trading-gateway-rs/tree/2f4a1083b760d494a3a990dfdf8c7954a3024a57/crates/finam-md-gateway) | Transport pump, reconnect/resubscribe, REST resync, Plan, M10 convergence и immutable canonical CAS. Continuous lifecycle, durable HOLD, calendar veto, single writer. |
| [finam-shadow-consumer](https://github.com/DKorolski/moex-trading-gateway-rs/tree/969cae2ffede27dc955bf56cdc31e478383d50c6/crates/finam-shadow-consumer) и [finam-shadow-models](https://github.com/DKorolski/moex-trading-gateway-rs/tree/969cae2ffede27dc955bf56cdc31e478383d50c6/crates/finam-shadow-models) | Independent reader, authority/context, SQLite и численные kernels. Numerical workspace тестируется отдельно. |
| [Исторический execution stack](../2026-12-03-engineer-transition/PROJECT_RU.md) | broker-truth, command/ACK, durable journal и операторские gates. Это исходная база для отдельной интеграции, не доказательство, что новый MD соединён с реальными ордерами. |

MD хранит данные всех фактически состоявшихся сессий; профиль consumer определяет, какая предыдущая допустимая сессия нужна модели. WeekdayOnly исключает ДСВД из модельного контекста, DSVD-aware может его использовать; отменённая сессия не подходит ни одному профилю. Сравнение ALOR/FINAM должно фиксировать календарь, auction exclusion, границы/label M10, начальное состояние, профиль и политику исполнения.

Канон не переписывается при позднем изменении OHLC/volume. Confirmed-empty — учтённый слот без цены/синтетической свечи, не потерянный бар. При pending и подтверждённо пустом слоте reference остаётся в WAIT_MODEL_POLICY: нельзя задним числом исполнить, ретаймить или объявить позицию закрытой. Разрыв линии не равен отказу всех инструментов; process active не равен READY. Для M1 READY после восстановления нужны проверенный resync и свежая DATA. Для M10 отдельно проверяются Plan/frontier и due slots. История после START/reconnect — context/reference, не LIVE.

## Что подтверждено и когда

| Срез | Доказано | Не доказано |
|---|---|---|
| NIGHT-2 / WP-B managed resume, 13.12 15:08:35 МСК | После одного принятого selective ACK и одного START: три M1 READY, три M10 CURRENT, HOLD=0; auth gen1→2. +575 canonical records, 9 сохранённых prefixes и 510 сохранённых bindings IMOEXF. Redis и consumer не перезапускались. | Только ограниченная выборка. Не clean session, не LIVE latency proof. Причина ночного ISSUANCE 401 не доказана. |
| EOD 13.12, независимый review | Во всех трёх линиях 55/55 учтённых M10 и согласованные EOD/Plan fingerprints. IMOEXF 54 priced + 1 empty; RIZ6 50 + 5; USDRUBF 51 + 4. | Не полная реконструкция всех OHLCV по underlying rows; не доказательство непрерывности WS. |
| Узкий read-only VPS срез, 13.12 22:18:58 МСК | MD, выделенный Redis и IMOEXF reference — active/running. MD Restart=no. Свободно около 19 GiB. Диагностический таймер RIH7 ждал 14.12 00:10 МСК, результата ещё не было. | Этот срез не проверял свежие candles, HOLD, auth, AOF или новые модельные сделки. |

Принятый NIGHT-2 Linux/amd64 ELF: `8a6ee98a028a7fdc6dd72765fd42bfd75a6eb9a642a097f2e6e5006b75d21057`. Принятый IMOEXF reference Linux/amd64 ELF: `cb971a2d15c55d0756ce88834ca1d42767622ec724d7d8d02f569cf909facd21`. Операционный профиль IMOEXF — WeekdayOnly reference-only, receipt не требуется, все виртуальные сделки counterfactual. Исторический BO-only профиль для micro и комбинированный Author41-short + Hybrid BO053 — разные объекты; выбор arm/config надо закрепить отдельно.

Действующие ограничения: MD работает с Restart=no; ACK/START только по отдельному exact scope. OPS-1 применяется точечно; WP-B установлен. Старые observer HOLD и partial evidence сохраняются; использование очередного OBS-3 — только при необходимости и с новым seed/scope, не повтором истёкшего окна. CONT-R1-1 — известный незакрытый дефект maintenance, не production incident: trim/rewrite/export закрыты. DB0 и legacy контуры не затрагиваются. Не повторять принятые квалификации без конкретного regression signal.

## Открытые параллельные работы

- **CAL3, P1:** revision 2 истекает 17.12 в 00:00 МСК. Revision 3, до 18.01.2027 00:00 МСК exclusive, принят как candidate, не как действующая policy. Сначала свежая официальная clearance, затем отдельный owner grant, одна замена и подтверждение effective revision/history; без рестарта.
- **USDRUBF reference:** exact source/build и wire contexts 10/11.12 приняты. Нужен оставшийся focused native systemd gate на подготовленном amd64-стенде; затем отдельные ACL/deployment review и owner permission. Дату первого model day и два предыдущих EOD перепроверить под фактическую дату, не переносить кандидат 14.12 автоматически.
- **RIH7:** one-use identity diagnostic — только проверка, не launch. Нужны actual FINAM asset/Schedule и Rust admission; потом additive mapping, отдельные dataset/Redis/runtime, first-start vs resume и read-only план защиты соседних линий при expiry. RIZ6 остаётся рабочей серией до фактического terminal/EOD 17.12, не до условного времени. Никакого переноса позиции, pending или контекста. 16–17.12 — кандидат data-only для собственных EOD, 18.12 — условный первый model day; без двух eligible sealed EOD модель ждёт.
- **AUTH-1:** опубликованы промежуточные типизированные диагностика и reconciliation. Остались атомарное закрытие admission, generation fence на всех write paths и focused negative gates; default Disabled. Не превращать 401/403 в общий retry и не разрешать запись при неподтверждённой auth. Исторические причины RI/IMOEXF и ISSUANCE 401 не объявлять доказанными.

## Что запросить для независимого аудита

1. **Рабочий источник:** принятый NIGHT-2 source/release, B-only result 12.12, managed-resume R1 result и supplementary EOD 13.12. Из них сверить lineage, runtime ELF, 9 prefixes и rollback/STOP/ACK границы. Exact managed-resume result ZIP SHA-256: `acf0edfb72a8a0bdb8b8401af7b521e62920d10c00f4a09bbdeb9022856ae537`.
2. **Reference:** итоговый WP2 969cae2f source/release и first-start/observation IMOEXF; независимый wire fixture, SQLite restart/transition/dedup, запечатанные контексты/виртуальные исполнения. Для USDRUBF — source/build/EOD proof и явный native partial, не RELEASE ACCEPT.
3. **Timing/execution:** WP1 release и его exact old baseline; последние WIP diffs из индекса; исторические no-send, position truth, durable command и micro scopes. Проверять, что в release не перенеслись неявные старые разрешения.

GitHub даёт source и индекс. Review ZIP с оригинальными receipts/hashes передаются владельцем отдельно по согласованному каналу и только в нужном объёме. Не публикуются raw journals, приватные запросы/ответы, PID/host inventories, credentials, account IDs, AOF, операторские approvals или bootstrap inputs. Текущий обзор не выдаёт чужое evidence за собственный native rerun и не даёт аудитору доступ к production.
