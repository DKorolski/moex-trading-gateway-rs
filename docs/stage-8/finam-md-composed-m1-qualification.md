# FINAM MD-only: сквозная локальная M1-квалификация

26.11.2026. Source increment после `8c846c4c7833135b1482f62f88d3c9f7d70f5013`.
Статус: local qualification, НЕ source review accept / Linux release / FINAM soak.

## Закрытые проверки

- Общий driver: реальный локальный HTTP auth/history → тот же auth state/admission
  → реальный WS HANDSHAKE/SUBSCRIBE/DATA → настоящий временный Redis.
- Обрыв: BACKOFF → новое WS-подключение → привязка новой подписки → resync от
  подтверждённого cursor с overlap. Пропущенная M1 добавляется через REST;
  ранее записанные M1 не меняются и не дублируются. REST-строка не доказывает
  свежий WS: READY честно сохраняет fresh_bar_observed=false.
- Gateway supervisor в отдельном процессе: READY → фактический SIGKILL →
  новый PID на том же namespace → загрузка старого cursor → resync →
  фактический SIGTERM → STOPPED, joined WS и exit 0. SIGKILL не считается STOP PASS.
- Потеря ответа: TCP-прокси читает APPENDED от Redis и закрывает соединение,
  НЕ передавая ответ publisher. Caller получает ошибку транспорта; новая попытка
  читает исходный exact record и не создаёт второй. Это уже не просто забытый
  caller receipt.
- STOP во время задержанного auth и history завершается менее чем за 1 секунду
  в fixture. Нет ложного READY. Повреждённая история без bars field не публикуется.

Это шесть явно выбранных Redis/integration parent gates вместе с предыдущими
publisher tests. Два cfg(test) child helper не считаются отдельными gates.
Общие broker-core/broker-finam regression tests сохраняются.

## Изменения production semantics

Production HTTP/WS origins остаются фиксированными. Loopback transport seam и
его переменные окружения существуют только в cfg(test); локальный executable
проверяется на отсутствие этих test markers. Публичный config не получил
endpoint override. FINAM auth/GET-клиенты, parser/admission и модели не менялись.

- STOP проверяется также до завершения initial Redis/auth/connect; уже
  установленный stop не требует второй notification.
- WRONGTYPE при чтении Redis — CANONICAL_INTEGRITY, не reconnect/timeout.
- SOURCE_HOLD и SECURITY_HOLD разделены; журнал/viewer сохраняют PID и sequence,
  чтобы reset connection generation при новом PID не путать с reconnect.
- Если обновить auth не удалось, публикация не продолжается после последнего
  проверенного actual expires_at. Атомарный контроль срока не блокирует pump
  ожиданием HTTP/mutex. Unit-тест не меняет production clock или provider expiry.

## Воспроизведение и границы доказательства

`python3 -B scripts/test_finam_md_gateway_local.py --output /absolute/new/evidence`

Скрипт сохраняет команды, stdout/stderr, исходные lifecycle JSONL, source hashes
до/после и удаление собственного Redis. Ничего не пишет в существующий Redis,
не обращается к FINAM/VPS, не использует реальные credentials.

HTTP fixture передаёт синтетические FINAM-shaped DTO и logical identity в тот же
admission. Это НЕ evidence получения данных с реального HTTPS origin и не полная
квалификация production HTTP adapter: его прежние отдельные regressions сохраняются.
Весь prefix Redis после server/power loss, все IO crash frontiers, реальная
15-минутная auth rotation, native Linux/systemd, M10/EOD и parity не заявляются.

Следующий необходимый срез — canonical sparse M10/session/EOD без модели, затем
единый MD source review и изолированный real FINAM bounded smoke/soak.
Не вводим новый recovery/governance framework и не возвращаем полный paper runtime.
