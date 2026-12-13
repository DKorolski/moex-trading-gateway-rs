# FINAM: входная точка для нового инженера-аудитора — 13.12.2026

**Где мы:** самостоятельный read-only MD и IMOEXF reference работают на VPS. Доказательств готовности к real-order micro-live пока нет. Следующий шаг для IMOEXF — сверить реальное model evidence и затем измерить доставку от закрытия M10 до фактического admission модели при бюджете 2 с. USDRUBF и RI идут параллельно, не блокируя IMOEXF.

1. [Архитектура, эксплуатационное состояние и evidence](SYSTEM_AND_STATE_RU.md).
2. [Путь до micro-live и критерии переходов](ROAD_TO_MICRO_LIVE_RU.md).
3. [Готовое сообщение инженеру и задание на аудит](MESSAGE_TO_AUDITOR_RU.md).

[Репозиторий FINAM/MOEX](https://github.com/DKorolski/moex-trading-gateway-rs). Для аудита использовать закреплённые SHA ниже: [main](https://github.com/DKorolski/moex-trading-gateway-rs/tree/main) — историческая интеграционная ветка, а не зеркало действующих контуров. Ссылки на ветки удобны для навигации; verdict всегда привязывается к exact commit/tree, а deployment — к точному артефакту и отдельному разрешению.

Этот индекс дополняет [handoff от 3 декабря](../2026-12-03-engineer-transition/README_RU.md). Публикация Git refs сохраняет проверяемые исходники; она не разрешает сборку, установку, активацию или изменение рабочих контуров.

| Срез | Ветка / exact source | Статус |
|---|---|---|
| NIGHT-2 MD | [accepted/md-night2](https://github.com/DKorolski/moex-trading-gateway-rs/tree/accepted/md-night2-20261211) · [2f4a1083](https://github.com/DKorolski/moex-trading-gateway-rs/commit/2f4a1083b760d494a3a990dfdf8c7954a3024a57) | SOURCE/RELEASE приняты; managed resume 13.12 принят. Операция завершена, без повторного ACK/START. |
| IMOEXF reference-only | [accepted/imoexf-reference](https://github.com/DKorolski/moex-trading-gateway-rs/tree/accepted/imoexf-reference-20261206) · [969cae2f](https://github.com/DKorolski/moex-trading-gateway-rs/commit/969cae2ffede27dc955bf56cdc31e478383d50c6) | SOURCE/RELEASE приняты; самостоятельный reference consumer работает. Не timing-constrained shadow и не ордерный слой. |
| USDRUBF reference-only | [accepted/usdrubf-reference-source](https://github.com/DKorolski/moex-trading-gateway-rs/tree/accepted/usdrubf-reference-source-20261211) · [fccff8e4](https://github.com/DKorolski/moex-trading-gateway-rs/commit/fccff8e4d2fd13ffae6c3a6b881c46339f0da40e) | SOURCE и exact build приняты. Final native RELEASE ACCEPT не заявлен; production ACL/install/START закрыты. |
| WP1 receipt | [review/md-m10-receipt-r1](https://github.com/DKorolski/moex-trading-gateway-rs/tree/review/md-m10-receipt-r1-20261203) · [1297708a](https://github.com/DKorolski/moex-trading-gateway-rs/commit/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55) | RELEASE ACCEPT в прежних границах. Receipt отключён на действующем MD; WP1 не нужен reference-only. Не подменять им более новый NIGHT-2. |

Независимые ветки разработки, **не принятые релизы**:

- [AUTH-1](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-auth1-20261213) · [0ddbbe6e](https://github.com/DKorolski/moex-trading-gateway-rs/commit/0ddbbe6e722a34000fefdaed794deba1d1ca5c4d): типизированный ISSUANCE и pending reconciliation. Общий generation fence для всех путей M1/M10/Plan/EOD ещё не интегрирован; recovery остаётся disabled.
- [RIH7 identity diagnostic](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-rih7-identity-20261213) · [3f17bd86](https://github.com/DKorolski/moex-trading-gateway-rs/commit/3f17bd86ffdedee4f865d1b1b79abc0565575c26): исходник диагностического помощника с явным Cargo feature; не runtime receipt и не разрешение на запуск RIH7.
- [RIH7/WP-B source preparation](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-rih7-md-wpb-20261213) · [b989dfd8](https://github.com/DKorolski/moex-trading-gateway-rs/commit/b989dfd85672415584e2c07c9c3ca821a3964b45): заготовки O2 и отдельные read-only ветки WP-B для first start/resume. Exact FINAM identity не привязана; mapping из mock не строится.
- [RIH7 historical projection](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-rih7-reference-20261213) · [29085d54](https://github.com/DKorolski/moex-trading-gateway-rs/commit/29085d54bb671608adeb689c7a660b46e16a6a7f): history-only проекция, без нового runtime и переноса RIZ6 state. Первый model day требует собственных двух eligible EOD.

В Git не размещаются рабочие credentials, env-файлы, private wire receipts, операторские разрешения, AOF, ZIP, журналы и build cache. Старые verdicts HOLD и ROOT_CAUSE_UNPROVEN остаются без изменений. Действующий MD, Redis, CAL3, операционные consumers и ограничения LIVE2s/600s этим индексом не меняются.
