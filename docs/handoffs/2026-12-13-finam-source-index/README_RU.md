# FINAM: индекс исходников и границы приёмки, 13.12.2026

Этот индекс дополняет [handoff от 3 декабря](../2026-12-03-engineer-transition/README_RU.md). Публикация Git refs сохраняет проверяемые исходники; она не разрешает сборку, установку, активацию или изменение рабочих контуров.

| Срез | Exact source | Статус |
|---|---|---|
| NIGHT-2 MD | [2f4a1083](https://github.com/DKorolski/moex-trading-gateway-rs/commit/2f4a1083b760d494a3a990dfdf8c7954a3024a57) | SOURCE/RELEASE приняты; managed resume 13.12 принят. Операция завершена, без повторного ACK/START. |
| IMOEXF reference-only | [969cae2f](https://github.com/DKorolski/moex-trading-gateway-rs/commit/969cae2ffede27dc955bf56cdc31e478383d50c6) | SOURCE/RELEASE приняты; самостоятельный reference consumer. Не timing-constrained shadow и не ордерный слой. |
| USDRUBF reference-only | [fccff8e4](https://github.com/DKorolski/moex-trading-gateway-rs/commit/fccff8e4d2fd13ffae6c3a6b881c46339f0da40e) | SOURCE и exact build приняты. Final native RELEASE ACCEPT не заявлен; production ACL/install/START закрыты. |
| WP1 receipt | [1297708a](https://github.com/DKorolski/moex-trading-gateway-rs/commit/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55) | RELEASE ACCEPT в прежних границах. Receipt остаётся disabled; WP1 не требуется для reference-only. |

Независимые ветки разработки, **не принятые релизы**:

- [AUTH-1](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-auth1-20261213): typed ISSUANCE и pending reconciliation. Нет интеграции общего generation fence по всем путям M1/M10/Plan/EOD; recovery остаётся disabled.
- [RIH7 identity diagnostic](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-rih7-identity-20261213): исходник диагностического помощника с явным Cargo feature. Git snapshot не является runtime receipt или grants.
- [RIH7/WP-B source preparation](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-rih7-md-wpb-20261213): заготовки O2 и две отдельные read-only ветки WP-B для first start/resume. Exact FINAM identity ещё не привязана; из mock/тестовых данных mapping не строится.
- [RIH7 historical projection](https://github.com/DKorolski/moex-trading-gateway-rs/tree/draft/finam-rih7-reference-20261213): отдельная history-only проекция, без нового runtime и переноса состояния с RIZ6. Первый model day обусловлен собственными двумя eligible EOD.

В Git не размещаются рабочие credentials, env-файлы, private wire receipts, операторские разрешения, AOF, ZIP, журналы и build cache. Старые verdicts HOLD и ROOT_CAUSE_UNPROVEN остаются без изменений. Действующий MD, Redis, CAL3, операционные consumers и ограничения LIVE2s/600s этим индексом не меняются.
