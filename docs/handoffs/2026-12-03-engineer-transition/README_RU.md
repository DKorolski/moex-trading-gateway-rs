# FINAM: передача новому инженеру-ревьюеру

03.12.2026, Europe/Moscow. Это маршрут полного аудита и отдельного review
последней итерации, не разрешение менять действующий сервер или торговать.

## Прочитать сначала

1. [Полное описание проекта и текущего положения](PROJECT_RU.md).
2. [Задание: общий аудит, затем focused R1 review](REVIEW_TASK_RU.md).
3. [GitHub: точные ветки, commits, сравнения и код](GITHUB_LINKS.md).
4. В переданном ZIP — `PACKAGE_MANIFEST.json`, exact исходники работающего9b,
   неизменённый R1 source-review ZIP, независимые заключения, managed-update
   result и последнее observation evidence. `verify_handoff.py` — offline check.

## Три разных объекта

| Объект | Идентичность | Граница приёмки |
| --- | --- | --- |
| Работающий самостоятельный MD gateway | `9b0fd7d491d5a8937bed35130167eac29a562c11` | SOURCE/RELEASE + managed-update PHASE B RESULT ACCEPT |
| Новый receipt/binding R1 | `1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55` | Локальные gates PASS; независимый SOURCE REVIEW ещё требуется |
| Эта documentation branch | `handoff/engineer-20261203`, descendant R1 | Только актуальная навигация; не новый qualified ELF |

Не использовать `main` как актуальный исходник MD: он остался на историческом
`ab0235a753d7b14f13337506b8b659f0452d3661`. Source review acceptance, Git push,
CI, Linux release, deployment и торговое разрешение — разные факты.
Core acceptance не охватывает destructive maintenance: CONT-R1-1 остаётся
известным дефектом исключённой stopped-operation поверхности, не «исправлен» scope.

Последний принятый сохранённый runtime snapshot: **03.12 21:32:48.797 МСК**.
В нём все три M1 READY, все три M10 CURRENT, HOLD map пустая, auth rotation есть.
Это не свежая проверка времени чтения handoff и не доказательство EOD/ночи.
Подготовка этого handoff не опрашивает и не меняет VPS.

Gateway оставить работать, receipt disabled. Operational consumers/models/orders,
DB0, maintenance/rewrite/export/trim CLOSED. Calendar rev1 истекает10.12 00:00МСК;
rev2 — DRAFT_NOT_CLEARED, fresh official check до08.12 и отдельное разрешение.
