# Полный engineering handoff: система, история и текущие границы

Дата03.12.2026. Часы — МСК, если не указано иначе. Сведения ниже имеют явный
as-of/source; сохранённое evidence не выдаётся за live запрос. Полный исходник
кандидата и работающего baseline передаются, не только diff MD crate.

## 1. Назначение и принятый практический путь

Проект — broker-neutral Rust MOEX stack с FINAM adapter и сохранением ALOR
численных моделей/семантики. Исторически развивались broker truth, dry/paper
command/ACK/durable execution, protected readiness и controlled operator harness.
Их наличие не разрешает стратегические реальные ордера.

Полный paper/O4 backlog сознательно отложен. Выбран минимально достаточный путь:
устойчивый самостоятельный MD → независимые shadow consumers → сопоставимое
model/parity evidence → отдельно согласованный live micro execution gate.
Не считать отложенные repeated-Market/LIMIT ветки закрытыми; не возобновлять весь
backlog без конкретной необходимости. Не вводить новую обязательную кампанию
из одинаковых smoke/суточных soak ради следующей проверки.

Операционная ALOR-модель используется как practical reference: gateway живёт
независимо от моделей, сохраняет subscriptions, переносит quiet time/reconnect,
делает resync и не переписывает уже опубликованный canonical prefix из-за late
revisions. Не копировать ALOR-specific auth/session/order assumptions в FINAM.

## 2. Карта исходников всего проекта

| Компонент | Роль и текущая граница |
| --- | --- |
| `broker-core` | Source-neutral DTO/IDs/order/trade/position/readiness, canonical aggregation |
| `broker-finam` | FINAM auth/REST/WS DTO/mapping, closed-M1 admission, bounded GET diagnostics |
| `finam-gateway` | Ранее разработанный gateway/broker-truth/shadow/execution infrastructure; не текущий standalone MD executable |
| `broker-cli` | Read-only probes и явно gated operator tools; `.env` не operational MD selector |
| `strategy-runtime-core` | Broker-neutral strategy/lifecycle semantics и исторические ALOR compatibility contracts |
| `runtime-command-bridge` | Command/ACK bridge; не подключён к постоянному MD как real-order consumer |
| `runtime-durable-service` | Durable identity/journal/recovery composition прошлых этапов |
| `finam-signal-shadow` | Ранний совмещённый candle/WS-primary runner, затем separated entry; не активный consumer нового continuous MD |
| `finam-md-gateway` | Текущий отдельный M1/M10/Plan/EOD continuous producer, без model/order dependency |
| `finam-shadow-models` | Отдельный numerical workspace, исключён из root workspace; не запускается автоматически `cargo test --workspace` |

В root workspace9 crates; numerical models имеют собственный Cargo.toml/Cargo.lock.
Rust edition2021, заявленный MSRV1.80. Cargo dependency pins и конкретный used
toolchain брать из source/release evidence, не из слова «recent» в старом README.
Исторические документы/acceptance разных этапов сохранены. Ни один старый
`current-status`, handoff-commit или `.github` job не заменяет exact manifest.

## 3. Фактически используемая и будущая архитектуры

```text
СЕЙЧАС: FINAM readonly auth + BARS WS / admitted REST
           -> finam-md-gateway (один writer, независимые инструменты)
           -> dedicated Redis/AOF: M1 + M10 + Plan/EOD + frontier
           -> status / bounded lifecycle journals

ПОСЛЕ ОТДЕЛЬНОГО ДОПУСКА:
  immutable canonical + durable post-readback receipt
           -> независимый read-only delivery
           -> собственный checkpoint/state/dedup каждой shadow-модели
           -> reference vs timing-constrained shadow comparison

  real order layer / live micro НЕ подключены и требуют отдельного gate
```

Подписки BARS, не QUOTES; quote-specific остановки совмещённого legacy runner
не являются текущим input gate candle-only MD/модели. Реальным будущим execution
потребуется отдельная политика цены/ликвидности/исполнения, не неявный перенос
shadow close-fill в реальные fills. История/seed не условие существования MD
process; модельный контекст — задача независимого consumer.

## 4. Market-data контракт и устойчивость

- Инструменты: IMOEXF, USDRUBF, explicit RIZ6. Symbol/board/tick/lot mapping
  строгий; RIZ6 не continuous symbol и не имеет автоматического rollover.
- FINAM account выбран явно из ранее согласованных материалов; readonly=true.
  Secret защищённо читается на host. Access token renew — по actual expires_at,
  с margin, single-flight. REST использует актуальный grant; поколения auth,
  connection, subscription DATA и readiness различаются. Token в evidence не входит.
- Каждый инструмент владеет своим WS/worker и M1/M10 progress. Heartbeat pump
  не ждёт REST/Redis: ping15s, matching pong deadline5s. Quiet/no-trade не является
  автоматически dead transport. SUBSCRIBE send не fabricated provider ACK.
- Backoff1/2/4/8/16/30s с jitter, ceiling600s для unresolved recovery. Нет лимита
  «три reconnect навсегда». Security/strict unknown protocol не blanket retry.
  Protocol/control allowlist и REST-resync allowlist сохраняются узкими.
- Bootstrap/recovery получает actual completed REST snapshots по chunk/range,
  с исходными requested/received times, HTTP status/body completeness/length/hash.
  Неполное mandatory source не превращается в harmless comparison Timeout.
- Sparse M1 допустимы по admitted source/range/calendar контракту. Пропуски
  не синтезируются. M10 = фактические M1 в фиксированных nominal boundaries.
  Confirmed-empty slot не выдумывает OHLCV/zero-volume bar. EOD — отдельная
  строгая проверка полного Plan/accounted inventory, не срабатывание таймера.
- WS-first кандидат и принятый REST fallback/terminal source не переписывают
  опубликованный канон. M1 inventory может измениться пока M10 ещё готовится:
  bounded re-read/rebuild/REST convergence, не автоматический corruption HOLD.
  Настоящие payload/hash/Plan/frontier/CAS/readback нарушения остаются fail-closed.
- Late price/volume revisions регистрируются audit-only. Общий feed у брокеров,
  одинаковые gaps или совпадение дневного close сами по себе не доказывают parity.

## 5. Continuous-v1 lifecycle и storage

Explicit schema2 continuous без `run_for_seconds`; schema1 bounded сохранена.
Dataset `continuous-v1` стабилен между instances. Dedicated Redis7/AOF always,
noeviction, no automatic rewrite/trim/TTL; namespace isolation плюс отдельный
instance и ACL, не иллюзия DB-specific Redis ACL. DB0 вне scope.

Один host writer.lock покрывает init/run/restart/ack/maintenance. Это не
distributed leader election. Sealed descriptor/nonce, attempts и durable HOLD
находятся вне Redis; live witness/epoch защищают identity, tails и frontier.
Missing marker/известный tail не разрешают новую bootstrap историю.

Обычный reopen валидирует сохранённый retained prefix и prior terminal attempt.
Unexpected crash без holds.json всё равно unclean. Настоящий lane/global HOLD
не стирается бесконечным restart. Restart=no, services disabled; enable не выполнялся.
Штатный STOP только MD не останавливает durable Redis.

STOP: cancel upstream → bounded join → strict tail readback → durable terminal
attempt. Root exit witness отдельно показывает physical containment, main success
и forced/unknown actions. Empty cgroup не доказывает exit0/fsync. Исторические
hard_deadline_proven=false и main exit1 не изменяются поздним review.
ACK — selective одноразовый operator transition по actual frozen hashes, не
repair и не запуск. Нельзя ACK/re-init/reseed автоматически.

Retention7/32/90 дней — исходные tested M1/M10/archive параметры, не разрешение
обслуживания и не профиль модели. Destructive maintenance CLOSED; auto trim нет.
Ресурсы наблюдаются в эксплуатации: Redis memory/AOF, disk headroom, journal
rotation. При запасе ресурсов не требуется сложная auto-maintenance до consumers.

**Известный незакрытый дефект CONT-R1-1:** stopped maintenance имеет зазор между
identity/archive precheck и destructive Lua mutation; independent synthetic
counterexample допустил APPLIED после подмены dataset/retiring row. Это не
исправлено и не было production incident. Core SOURCE ACCEPT798 ограничен
run/init/managed resume/STOP/status, не всем CLI. Stopped rewrite/export также
не получили blanket atomic-identity qualification. Первый deployment разрешён
с исключением этих операций: destructive writer commands запрещены ACL,
maintenance credentials/timers не provisioned. CLOSED — scope restriction,
не утверждение устранения дефекта. Будущая maintenance correction отдельная.

Calendar policy различает quiet/nontrading и exceptional veto/direct disconnect.
File replace — proposal до effective revision/hash acceptance; expiry fail-closed.
Rev1 действует до10.12 00:00МСК. Rev2 draft до17.12 structurally ACCEPT, но
DRAFT_NOT_CLEARED. До08.12 обновить официальные сведения, затем отдельно разрешить
roll-forward заранее до expiry; normal valid update не требует restart.
Нельзя переносить отменённые28–29.11 в model context. ДСВД5–6.12 по последнему
сохранённому official reference не доказывает фактическое участие инструмента.

## 6. Вехи и границы acceptance

| Веха | Что известно, а что не следует из неё |
| --- | --- |
| Исторические O2/O3 | Приняты exact bounded slices; не разрешение постоянного real trading |
| 13.11 model handoff | IMOEXF/USDRUBF/RI numeric ports и source mapping; не текущая live parity |
| 23–26.11 separation | Recovery MD отделён от model lifecycle; затем выбран standalone gateway-first |
| 30.11–01.12 overnight R1, source bb6ccc96 | HOLD_OR_PARTIAL сохраняется; terminal/EOD положительны, точные финальные причины не доказаны |
| Focused correction0254ba61 и active run01.12 | RESULT ACCEPT:282/282 due,60/60 fully observed,9/9 conflicts converged; natural reconnect восстановлены;11/60 M10 late>2s |
| Continuous79831a02 | Source/release/deployment/FIRST START accepted; затем зафиксирован IMOEXF M1 HOLD |
| REST-resync9b0fd7d4 | Source/release accepted; typed rejecting-branch diagnostics и narrow retry, не доказанная причина старого incident |
| Managed update03.12 | PHASE A/B ACCEPT: один selective ACK IMOEXF:60, один START, тот же Redis/dataset,9 prefixes сохранены |
| Observation03.12 21:32 | ACCEPT; три READY M1, три CURRENT M10, auth rotation; новая full-session/model readiness не принята |
| Receipt2fc94716 | Архитектура A+B принята, SOURCE CHANGES REQUESTED:2 P1 + conflict-handling P2 |
| Receipt R1 1297708a | Исправления и local PASS, SOURCE REVIEW PENDING; не release/установка |

Original RI PROTOCOL и IMOEXF terminal incidents — ROOT_CAUSE_UNPROVEN.
Воспроизводимые source defects не переименовываются в установленную причину
старого сообщения, которого нет в raw evidence. Нельзя объединять разные incidents
по одному слову PROTOCOL или выдавать отсутствие corruption за полное before/after
byte proof, которого не предоставляли.

## 7. Последнее подтверждённое operating state

SOURCE9b0fd7d491d5a8937bed35130167eac29a562c11, production Linux/amd64 ELF:
`c667df698eb1a96dd8b78f38ed11938ef66db6513c94e5d737200cff6b0eec78`.
Managed-update installation overlay менял только ELF и matching core_entry.
492 восстановленных historical M1 после ACK не получают LIVE credit.

As-of03.12 **21:32:48.797МСК**: тот же новый process instance после managed update,
прежняя Redis identity, holds={}, three M1 READY/fresh DATA, M10 CURRENT88/88 due
из102 Plan slots каждого. Auth generations1/2/3 наблюдались, DATA после rotation.
В этом коротком срезе natural recovery NOT_EXERCISED; предыдущие реальные
reconnect из другого run не подменяют его наблюдения.

9 новых M10:7 post-readback<=2s,2 USDRUBF late6624/7604ms после candidate convergence.
Это MD publication latency, не actual consumer delivery. Consumer сейчас отсутствует.
IMOEXF20:13 отсутствует в standalone/embedded/retained REST согласованно — sparse,
repair не нужен; отсутствие не объявляется proof of zero trades.

Ресурсы в том snapshot: Redis4.09MiB/512MiB, AOF29.47MiB, disk20.30GiB,
journals48MiB при configured256MiB; fsync delayed0, write ok. CLIENT SETINFO
объяснил startup ERR, новых error classes не нашли; не каждый последующий ERR
независимо атрибутирован. ACL не менять ради этого.

Requested journal cutoff21:32:38.890, actual last event21:32:43.020.
1272 within+5 overflow=1277; raw/end cursor сохранены. Helper correction ACCEPT.
EOD тогда NOT_DUE, terminal close23:50; сегодняшняя ночь/следующая сессия не
подтверждаются этим snapshot. Новый VPS срез при подготовке handoff не выполнялся.

## 8. Модели и будущий consumer

Актуальный numerical reference: handoff ALOR13.11, SHA/profiles/oracles в
`crates/finam-shadow-models/provenance.json` и `profiles/*.json`:
IMOEXF Author41-short + Hybrid BO053; USDRUBF Previous-day07 H4/W4;
RI Author41/42 prospective07. Старый freeze27.09 — исторический reference,
не текущий ALOR export. Parameters/feedback/virtual qty/costs не менялись receipt R1.
Riskgate не используется и вне текущего scope; его legacy code не activation gate.

Numerical/oracle PASS не доказывает operational delivery или экономику задержек.
Profiles weekday-only и DSVD-aware — независимые identities/checkpoints. Previous
context — последняя фактически состоявшаяся eligible session с instrument
participation и verified Plan/EOD, не today-1. Missing required latest context
не разрешает silent fallback на пятницу/новый zero-position seed.

Future live binding: immutable canonical/Plan/frontier authority, durable
post-readback receipt, проверенная persistence и actual admission на model boundary
<=close+2000ms. 2001ms/recovery/history/replay — context-only; никакого hindsight
intent/виртуального исполнения. Late-context воздействие на position/exits требует
явной model policy. Exactly-once реальных внешних ордеров здесь не обещается.

Receipt R1 реализует opt-in A + только offline B: exact epoch/effective-policy
revocation, strict second LOOKUP, producer cutover первого полного M10 после START,
consumer warmup/replay/live boundary, atomic checkpoint/state/dedup и terminal
BindingError. Старые receipts immutable и без boundary не получают LIVE.
Default flag=false; operational ACL ещё не расширялась. Readiness MD не LIVE модели.

После приёмки/квалификации сначала один независимый consumer, затем остальные.
Reference vs timing-constrained shadow сравнивать при одинаковых inputs/profiles,
с реальными admission times, missed intents и экономикой задержек. MD-only дни
не являются model/parity sessions. Требуемые сессии и micro gate согласовать
отдельно; не вводить автоматически новую20-дневную кампанию.

## 9. Что остаётся сделать

1. Новый инженер: полный системный аудит с разделением legacy/source/runtime
   и evidence gaps; затем focused review1297708a против2fc94716 и operating9b.
2. После R1 SOURCE ACCEPT — exact Linux/amd64 release; native Redis7.0.15,
   concurrent three-lane + long Plan receipt latency/contention/timeouts/AOF,
   strict fencing/policy/STOP/legacy compatibility. Новый24h soak не нужен.
3. Только после deployment acceptance/owner permission — managed transition
   на same dataset. Сейчас никакого ACK/STOP/restart/ACL/config update.
4. Продолжать ordinary EOD/night/next session/DSVD observations, cursor-bounded
   chunks, раздельные transport/binding/resync/READY/DATA timings и capacity.
5. Calendar clearance/update до expiry; отдельная authority.
6. Независимый consumer binding/deployment после отдельных согласований,
   operational model sessions/parity, затем real-order micro gate.
7. Отдельно reconcile main/governance authority drift перед merge в main.

## 10. Git, тесты и ограничения передачи

GitHub public. `main`ab0235a7 — исторический O2 merge, не operating MD source.
До публикации этой передачи candidate vs main:100 unique source commits и
1 main-only merge; после docs commit counts изменятся. Поздние22 source commits
после опубликованной21.11 ветки были локальные. Точные remote SHA после push
приведены в packaged `GIT_PUBLICATION.json`, а не угаданы по локальным origin refs.

В27.11 authority check обнаружен inherited `production file-count drift`.
В этой передаче current_tree_ci_gate не запускался, authority/CI не repinились.
Это open governance/integration item, не доказанная новая runtime ошибка.
Никакого merge/main push/rebase/force push. CI triggers: PR и push main; публикация
review/docs branches не означает CI PASS. Локальные focused tests не full CI.

R1:49 gateway unit,29 explicit Redis/Rust gates,413+109 broker unit,
24 consumer+4 boundaries+6 envelope+8 log-view Python, fmt/clippy/portable PASS.
Redis7.4.7/Docker Desktop local, не native7.0.15 production latency. Полные logs
в exact R1 ZIP. Его SHA не меняется ради docs handoff.

9b release: independently повторены47 gateway unit,4 broker diagnostic,
18 integration и5 release-scope; old→new dataset compatibility принята.
Это конкретная qualification, не blanket workspace/strategy/live readiness.

Основной локальный checkout старый/dirty и не является active source. Его
изменения broker-cli/docs и незакоммиченные файлы сохранены, не включены в push
и не смешаны с exact source. Документация обновлена в отдельном clean worktree.
В ZIP нет credentials/.env/private inputs/AOF/production binaries/heavy builds.
Полные source archives и исторические verdicts сохранены без переименования HOLD.
