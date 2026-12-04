IMOEXF independent reference consumer — внутренняя итерация 1
Дата: 04.12.2026. Base: 1297708a. НЕ operational consumer и НЕ итоговый SOURCE REVIEW.

Назначение
Локальная библиотека проверки canonical DTO и независимого durable reference state.
Нет CLI/service/Redis reader, сети, ACK, записи в canonical namespace и dispatch ордеров.
Подключение этой библиотеки к работающему continuous-v1 не выполнено и не разрешено.

Реализовано
1. Проверка descriptor/start nonce, exact Plan, strict JSON, slot/proof/hash,
   последовательности, retained prefix/frontier и EOD. DayExport — недоверенный DTO.
   Успешная проверка доказывает внутреннюю согласованность, НЕ происхождение от
   live Redis, AOF durability или actual delivery. Нужен будущий network binding.
2. В Plan из 102 слотов 06:50 считается preopen/context только при auction в
   принятом calendar. 07:00–23:40 дают 101 regular шаг неизменённому IMOEXF kernel.
   Выходные — profile context-only. Неизвестная сетка не подгоняется под модель.
3. Weekday-only и DSVD-aware выбирают свои две предыдущие разрешённые сессии из
   независимого expected-session calendar; наличие строк не определяет календарь.
   Только sealed EOD может стать anchor. Missing latest => локальный CONTEXT_HOLD,
   без fallback на более старую доступную сессию. Отменённые дни нельзя включать
   в expected-session calendar. Он фиксируется на текущую модельную сессию.
4. SQLite synchronous=FULL, отдельный journal на binding/profile, single writer.
   Input identity, disposition, cursor, dedup, checkpoint и marks коммитятся вместе.
   Reopen проверяет cursor/state и воспроизводит checkpoint через прежний kernel.
   Каждый START получает fresh durable generation с фактическим временем.
5. Все вычисления reference_counterfactual; LIVE и order emission всегда false.
   Historical catch-up не получает торговый LIVE credit даже при быстром replay.
   Отдельной timing-ветки нет; нельзя превращать reference state в timing state.
6. Ошибка входа/префикса переводит binding в typed terminal BindingError и durable
   blocked latch. При отказе записи latch текущая instance остаётся poisoned.
   Никакого автоматического сброса/re-init. Ошибка consumer не меняет MD gateway.
7. Confirmed-empty сохраняет учёт Plan, но не выдумывает OHLC. Пока reference flat
   и без pending — слот учтён без kernel step. При открытой/pending позиции — local
   EMPTY_EXECUTION_SLOT HOLD, без синтетической цены или flatten. Это ограничение
   текущего foundation; отдельную политику для такого случая ещё нужно согласовать.

Проверки
cargo test -p finam-shadow-consumer --locked --offline
cargo clippy -p finam-shadow-consumer --all-targets --locked --offline -- -D warnings
cargo test --manifest-path crates/finam-shadow-models/Cargo.toml --locked --offline
python3 -B scripts/finam_shadow_consumer_foundation_verify.py

Provenance pure validation mirrors
contract/calendar.rs <- MD src/m10/calendar.rs, тот же Plan/calendar validation.
contract/slot.rs <- MD src/m10/slot.rs, те же aggregation/proof validation predicates.
contract/session.rs <- только Eod/Session DTO + validation из MD src/m10/store.rs.
strict.rs <- MD src/protocol/strict.rs (duplicate JSON keys).
Изменены пути импортов, видимость id/fingerprint и преобразование публичного Record
через public protocol::check; ни Store, CAS, Lua, writer, ни network не копировались.
validation_pins.json фиксирует неизменность ВСЕХ MD Rust sources и численных kernels.
Mirror — временная независимая read-only projection, не новая authority для канона.

Что остаётся во второй внутренней итерации WP2
- Настоящий read-only Redis reader: exact dataset identity, coherent paged range,
  стабильность Plan/frontier на границах чтения, bounded polling/STOP и rebind guards.
- Самостоятельный runtime/config/ACL/service proposal без права записи в MD.
- Реальная привязка model context archive: dataset начался 03.12, прежней истории
  может не хватать; история не превращается в observed/live evidence.
- Loopback/disposable Redis tests: writer ACL denial, reconnect, delayed/missing/
  reordered data, actual START generation, STOP и crash/reply loss процесса.
- Проверка facade на тех же ALOR reference traces через новый adapter, не только
  прежний fixture executable. Прежние численные kernels и profiles не меняются.
- Capacity/retention consumer DB и manifest итогового одного SOURCE REVIEW WP2.
Не выдавать foundation tests за доказательство фактической доставки consumers.

WP1 отдельно
Exact Linux release собирается из чистого принятого 1297708a, а не этого worktree.
Локальная ARM->amd64 эмуляция не заменяет native qualification. Нужны отдельно
разрешённые native Redis7.0.15 concurrent 3-lane + long-Plan latency/AOF/STOP gates.
До release/deployment acceptance receipt остаётся disabled. LIVE budget 2s,
recovery600s, Restart=no, maintenance/models/orders/DB0 CLOSED сохраняются.
