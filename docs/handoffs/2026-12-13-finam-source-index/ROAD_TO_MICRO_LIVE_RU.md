# От FINAM reference shadow до IMOEXF micro-live

[К индексу](README_RU.md) · [Что уже подтверждено](SYSTEM_AND_STATE_RU.md)

**Текущий статус:** работаем на ступени reference shadow. Переход имеет смысл делать сначала на одной линии IMOEXF: у неё есть работающий источник и standalone reference. Это инженерный приоритет, не решение торговать. USDRUBF/RI, полный исторический paper/O4 backlog и автоматизация обслуживания не входят в критический путь первого IMOEXF micro.

| Ступень | Что должно быть доказано перед переходом | Статус |
|---|---|---|
| 1. Рабочий MD и reference | Фактические canonical inputs, EOD, sealed предыдущие сессии, воспроизводимые state/virtual trades на идентичном входе; после recovery нет дублирования и прошлого LIVE. | Процессы работают, wire/numerical parity принята в проверенных границах. Нужен свежий аудит фактических модельных дней, не новый обязательный суточный soak. |
| 2. Timing-constrained shadow | Независимый receipt delivery и durable checkpoint; измерен путь до **фактического admission модели**. Ни один поздний/replayed slot не порождает новое исполнимое решение. | WP1 RELEASE ACCEPT на старой ветке; receipt в production отключён, operational timing consumer отсутствует. |
| 3. Execution без отправки | Один точный профиль + контракт, отдельно квалифицированный read-only/no-send execution path; simulated broker faults, durable intent/reconciliation, kill/STOP/EOD доказаны. | Есть исторические строительные блоки; интеграция нового source/timing consumer с ними не принята. |
| 4. Первый one-shot live micro | Точный пакет с независимым review, свежий preflight и отдельный one-use GO владельца. Одно разрешённое действие, подтверждение broker truth и итоговый review. | **CLOSED.** Ни размер, ни профиль, ни тип заявки, ни окно этим планом не утверждаются. |
| 5. Повторяемый strategy-driven micro | Отдельный decision gate по фактически наблюдавшимся результатам и доказанной устойчивости. | **CLOSED.** Первый one-shot не открывает постоянный live dispatch. |

## 1. Подтвердить реальное reference-поведение IMOEXF

- Операционно: CAL3 до expiry; продолжать bounded наблюдение за canonical completeness, auth/WS recovery, EOD и ресурсами Redis/AOF/journald. По сбоям различать transport, binding/security, storage и consumer policy. Если естественного reconnect не наблюдали, так и писать: NOT_EXERCISED. Не устраивать искусственные сбои на production.
- Модельно: закрепить exact profile, календарь и вычет аукциона, начальное состояние, checkpoint и правила виртуального исполнения. В verified canonical evidence показать model inputs → state → intents → виртуальные fills/EOD, включая дни без сделок, рестарт и confirmed-empty. Если pending sparse-слот вызвал WAIT_MODEL_POLICY, оценить как это ограничивает предполагаемый micro; не менять ядро, не додумывать цену и не ретаймить. Сравнение одинакового ряда отдельно от сравнения рыночных feeds.
- Для первого micro исторический [IMOEXF BO-only reference](../../stage-8/imoexf-bo-shadow-to-live-micro-reference-20261028.txt) — кандидат для сверки с текущим shadow, а не утверждённые параметры. Несколько reference arms не означают разрешение всем торговать одновременно. Владелец отдельно выбирает один profile и критерии GO.

## 2. Доказать 2 секунды до модели, а не только до Redis

Подготовить focused совместимый source/release на актуальном NIGHT-2 или его принятом преемнике: **не ставить старый WP1 ELF поверх NIGHT-2**. Сохранить fixes, Redis dataset и canonical payloads/CAS. Отдельно согласовать deployment/flag и независимый read-only timing consumer. Снять три разных timestamps: canonical post-readback, durable receipt persist/ack, actual consumer admission. Отсчёт — от фактической границы закрытия M10 по Plan, не от label начала свечи. 2000 мс включительно; 2001 мс, catch-up, warmup/replay и неподтверждённое время — CONTEXT_ONLY.

Authority — canonical Plan/order/frontier, не arrival order receipts. Нужны bounded negative tests: missing/late/out-of-order/duplicate receipt, reply loss, restart до/после SQLite commit, terminal/empty slot, нарушение clock и отказ Redis. State, checkpoint и dedup — один локальный commit. Отказ timing consumer не должен ломать MD и работающий reference.

Одновременно сравнить unrestricted reference и timing-constrained shadow на одинаковых inputs: доля admitted <=2s и причины skips, задержки по стадиям, влияние на входы/выходы/состояние и результат в согласованной симуляции с комиссией, спредом и проскальзыванием. Порог приемлемых skips/экономического расхождения и объём representative evidence согласовать **до** сбора. Срез 01.12 (11/60 M10 после 2 с) — историческое свидетельство риска, не текущий SLA. Не считать virtual close-fill фактической ценой заявки.

## 3. Проект no-send для одного arm

Использовать существующие [one-shot micro gate](../../m3j14-one-shot-micro-execution-gate.md), broker-truth и durable command surfaces как отправную точку. Повторно привязать их к текущему exact producer/consumer и профилю. Отдельно от numerical riskgate нужны execution safety controls:

- свежие position/order/fill truth, подтверждённая flat или иная одобренная исходная позиция, ноль неизвестных/осиротевших active orders, точный контракт и календарь;
- строго утверждённые account/contract/arm, объём, лимит заявок, тип заявки, price/market-data freshness, рисковые пределы и одобренная EOD/выходная политика; отдельный ограниченный execution credential вне MD/consumer;
- durable intent **до** отправки, idempotency/reconciliation; ACK не fill. Timeout/unknown outcome не разрешает слепой повтор. Проверки reject, partial/late fill, lost ACK, disconnect, restart с pending, запрета exit свыше подтверждённого остатка и отсутствия historical dispatch;
- блокировка новых команд при stale book/quote по принятому исполнению, auth/calendar/HOLD, превышении лимита или двусмысленном broker truth. Kill/STOP блокирует новые заявки, но не гарантирует отмену или flat; это отдельно подтверждается брокером, есть runbook для оператора.

До GO — mock/loopback и no-send evidence, без загрузки рабочего trade credential, без реальных запросов на заявки. Аудитор должен дать отдельный verdict по integration/reconciliation и показать, где намерение становится внешним действием. Не переносить ALOR-специфичный ACK/fill transport в FINAM.

## 4. Принятие micro-live

Только после закрытия критических замечаний и acceptance точного execution package: свежие market data, auth, calendar, account/broker truth, guards и оператор на связи. Отдельное разрешение владельца на один bounded one-use GO с максимальным объёмом, количеством команд и TTL. Отдельно прописать полномочия оператора на отмену/выход при штатном и аварийном сценарии; лимит входов не заменяет план закрытия риска. При drift, неоднозначности или пропуске окна — HOLD, без повторного dispatch. Отчёт с фактическими ACK/order/fill/position, остатком и EOD перед любым расширением. Проектирование и review этого handoff не открывают ордерный слой.
