# FINAM: сначала независимый MD gateway

Актуализация 27.11.2026: source/release `bb6ccc96` и exact-date execution приняты;
после разрешения владельца gateway запущен в 10:37 МСК. Стартовый снимок 10:38
подтверждает READY и новые закрытые WS M1 всех трёх инструментов в отдельном Redis.
Bounded результат ещё PENDING до STOP/проверки после 11:22 МСК; модели не подключены.
Точные identities, Git scope и ограничения — в
[checkpoint 27 ноября](finam-md-gateway-ready-checkpoint-20261127.md).
Запись ниже сохранена как план/история source-среза 26 ноября.

Дата: 26.11.2026. Решение пользователя после HOLD separated host R1.
Source baseline: `dc215abcf57b119d7b58a0495b0ba561b25feac2`.

## Причина смены порядка

В попытке 26 ноября WS ещё не запускался: остановился admission модельных inputs.
Обнаружено статическое несоответствие bootstrap reference календарному диапазону.
Это не доказательство падения FINAM transport. В принятой separated реализации
MD actors отделены от расчёта, но operational entry всё ещё требует допуска
модельного комплекта. Для отладки шлюза этот барьер не нужен.

Целевая схема: `FINAM → MD gateway → Redis Streams → независимые shadow consumers`.
Модели не входят в зависимости gateway, не выбирают его время запуска и не
участвуют в подтверждении публикации баров. Численные стратегии не меняются.

## Текущий законченный source-срез: M1 и журнал

Отдельный `finam-md-gateway`: явный private config, проверенный readonly/account/
actual expiry, BARS WS, heartbeat, bounded reconnect/resubscribe, REST overlap и
сохранённый в Redis M1 cursor. Используются существующие FINAM auth/GET-клиенты,
Decimal mapper и admission закрытой истории. QUOTES не требуются.

Точный ID M1 и атомарный append/dedup с readback сохраняют исходную запись при
повторе. Исходный receipt, finalization и publication имеют отдельные времена.
Поздние изменения — диагностические revisions, а не переписывание уже выданного
бара. Пустая минута не заполняется синтетической свечой.

Логи различают START, AUTH_READY, WS_CONNECTING, HANDSHAKE, SUBSCRIBE_SENT,
первый проверенный BARS DATA, RESYNC, READY, публикацию, BACKOFF и новую connection
generation. Привязка по DATA не называется отдельным явным ACK провайдера.
READY не доказывает готовность моделей; REST не выдаётся за свежий WS.
Секреты, account_id, subscription key и произвольный ответ брокера не выводятся.

Локальные проверки: unit/negative, реальный loopback HTTP/WS, временный Redis,
reconnect/resync, новый процесс gateway после SIGKILL, SIGTERM/join, потеря
фактического ответа Redis после записи и STOP во время startup/resync.
Они НЕ являются FINAM soak или доказательством всех crash frontiers gateway.
Подробности и команды — в
[README crate](../../crates/finam-md-gateway/README.md).

## Остаток до подключения моделей

1. Сквозной M1 driver локально проверен: HTTP auth/history + WS + Redis,
   reconnect/resync, process restart, неоднозначный ответ публикации и STOP.
   Fixture transport не подменяет реальную FINAM-квалификацию. Recovery/clock/
   latency проверяются дальше в необходимом объёме для M10 и bounded smoke.
2. Sparse M10 и session/terminal/EOD реализованы opt-in, с отдельным source-планом
   и пустыми accounting slots, НЕ свечами. M1/M10 restart локально проверен;
   реальная EOD-сессия и latency пока не квалифицированы.
3. Один MD source/publication review, Linux release и точный изолированный
   bounded smoke/soak: реальные бары трёх инструментов, auth rotation,
   reconnect/resubscribe, resync, process restart и сессия с EOD. Сопоставление с
   REST честно показывает revisions и задержки; не требует заранее 20 сессий.
4. Только после MD-приёмки — один shadow consumer с собственным checkpoint,
   затем остальные. Отказ модели не останавливает gateway или другую модель.

Новая operational установка/запуск ещё не выполнены. M10/EOD имеют только локальную
квалификацию. Redis server/power-loss durability требует проверки persistence,
локальный Redis тест этого не доказывает. Утрата всего Redis namespace — не
обычный process restart и не может считаться доказанным непрерывным prefix.

## Сохраняемые границы

Старый HOLD и его evidence не изменяются. P0, старые units/контейнеры и DB0 не
трогаем. Новая instance/Redis namespace выбираются перед deployment; restart
означает процесс новой MD instance, не reboot VPS. Shadow execution, реальные
ордера и live micro этим срезом не разрешаются. Новый recovery/governance
framework и полный paper execution не входят в работу.
