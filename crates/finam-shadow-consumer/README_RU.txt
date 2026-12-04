IMOEXF independent reference-only consumer V1 — SOURCE REVIEW CANDIDATE
R1 correction04.12.2026 (baseline6e9107aa): exact context/EOD dependencies
persisted in existing SQLite sessions row, schema user_version=2. No implicit
migration from undeployed R0 prototype DBs. Restart/reconnect/transition rechecks
at most two active contexts plus latest known EOD before resuming the model.
Missing/changed accepted EOD or sealed regression blocks consumer, not WAIT.
Future unknown Plan with no canonical rows remains WAIT; rows without Plan corrupt.
Historical checkpoints replay fully at open/start, only current session on poll.
Independent captured-wire control is in fixtures/captured-wire-r1, with explicit
9b/native-prefix and retained terminal/EOD provenance. It aggregates embedded M1
via Python Decimal, not VerifiedDay::model_input. Original payload bytes unchanged.
Calendar extension is append-only after latest accepted model date; past edits
block even at a sealed-session transition. A polling timestamp alone no longer
emits CONSUMER_STATE every second. Operational deployment remains CLOSED.

04.12.2026. Base1297708a, internal milestone e64ca0ee. Не deployment/activation.

Scope
Самостоятельный read-only Redis reader, reference runtime/CLI, свой SQLite
checkpoint. Нет FINAM API/WS, writer/CAS, USDRUBF/RI, timing shadow или orders.
Рабочий MD9b0fd7d4 не изменён. Receipt disabled поддерживается; receipt keys не читаются.

Canonical binding
Exact descriptor/start nonce, Plan, strict JSON, slot/proof/hash, порядок,
retained prefix/frontier и EOD. XRANGE COUNT8, до144 слотов/16MiB на день,
bracketed atomic identity/frontier/latest-tail witnesses до и после чтения.
Append во время чтения => WAIT_SNAPSHOT/retry. Подмена identity/известного
prefix/frontier/proof => blocked consumer, без repair. Out-of-day tail
проверяется против своего Plan. Cursor следует Plan, не receipt arrival order.

Plan adapter и численная модель
06:50 preopen/context только при auction в source Calendar; regular07:00–23:40
дают101 slots. Неизвестная сетка не подгоняется. Выходные — context-only.
Weekday-only/DSVD-aware используют отдельные journals и выбирают две предыдущие
eligible EOD сессии из независимого согласованного expected-session calendar.
Missing latest/EOD -> WAIT_CONTEXT, без fallback на старые доступные строки.
Сегодняшние пропущенные реальные slots восстанавливаются как reference, не LIVE.
Численные kernels/profiles прежние. Новый adapter отдельно сравнивается с прежним
Store+NumericalSession на идентичных OHLC/state/trades. Legacy ALOR comparator —
дополнительная regression, не доказательство нового reader.

Confirmed-empty
- Валидный accounting slot, не corruption и не синтетическая свеча.
- Flat или открытая позиция БЕЗ pending: учесть слот без kernel step, изменения
  bars-held/индикаторов или fill/stop по отсутствующей цене.
- Pending exact next-slot execution: WAIT_MODEL_POLICY. Checkpoint/pending
  сохраняются; нет terminal corruption latch, retiming, виртуальной цены.
  Kernel apply требует exact scheduled timestamp. До отдельного решения о
  численной семантике эта reference модель не идёт дальше такого слота.
  Gateway/другой consumer работают независимо.
- EOD с unresolved model не объявляется model-complete и не скрывает позицию.

Durability/lifecycle
SQLite FULL/DELETE, owner700 dir/owner600 DB, writer flock. Input identity,
disposition, cursor, dedup, checkpoint и marks коммитятся вместе. Reopen
проверяет cursor/state и causal replay. Каждый START fresh durable generation.
SIGINT/SIGTERM штатно останавливают reader. Redis loss/timeout => WAIT_REDIS,
reconnect без terminal latch. Integrity/security => durable consumer blocked,
exit70, Restart=no; run не делает init/reseed/ACK/reset.
Все state/trades counterfactual, LIVE=false, orders=false, включая быстрый catch-up.
REFERENCE_CAUGHT_UP_TO_RETAINED не означает fresh/timely LIVE; source close и poll
timestamps показываются раздельно. Timing branch CLOSED, LIVE2s не изменялся.

Operational proposal
deploy/finam-shadow-consumer/reference-v1: service, bounded journald, pure ACL
generator. Только proposal. В production нужен отдельный Unix user, не MD writer.
DB growth ограничен max_db_bytes со STOP, без auto trim. Exact calendar/model/
binding hashes в owner600 config, Redis URL — отдельный owner600 file.
Fixture UID999/GID996 относится только к isolated tests, не к production consumer.
Redis ACL не ограничивает SELECT номером DB: DB15 pin проверяется в reader.
Ни test, ни runtime не обращаются к DB0.

Проверки
cargo test -p finam-shadow-consumer --locked --offline
cargo clippy -p finam-shadow-consumer --all-targets --locked --offline -- -D warnings
cargo test --manifest-path crates/finam-shadow-models/Cargo.toml --locked --offline
python3 -B scripts/finam_shadow_consumer_foundation_verify.py
Redis tests ignored по умолчанию: только собственный disposable Redis и
FINAM_CONSUMER_TEST_REDIS_URL / FINAM_CONSUMER_TEST_BINARY. Не рабочий Redis:
fixture helper запрещает6397. Проверяются NOPERM для корректных write-команд,
foreign key denial, receipt-off, concurrent append, reconnect, STOP, CLI restart,
canonical->model parity. SIGKILL до/после SQLite commit проверяет exactly-once
virtual entry, checkpoint/cursor и повторную доставку без повторов.

Validation mirrors (source1297708a)
contract/calendar.rs <- MD m10/calendar.rs; slot.rs <- MD m10/slot.rs.
contract/session.rs <- только Eod/Session DTO+validation из MD m10/store.rs.
strict.rs <- MD protocol/strict.rs. Изменены imports/видимость id/fingerprint и
конверсия public Record через protocol::check. Store/CAS/Lua/writer не копируются.
48 pins всех MD Rust sources и numerical kernels/profiles подтверждают invariants.

Ограничения
WP2 — SOURCE candidate, не release/deployment. Фактические model sessions/parity
наблюдения ещё не проводились. Нужна достаточная retained EOD история до первого
model day и согласованный future calendar. Pending-empty policy wait указан явно.
Maintenance, orders, timing и universal framework вне scope.
