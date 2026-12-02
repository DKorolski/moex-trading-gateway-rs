# Контракт будущего независимого shadow consumer

Source-срез02.12.2026 фиксирует только контракт и offline fixtures, не bridge,
consumer group, Redis reader loop, operational checkpoint или запуск моделей.

MD публикует canonical M10 и Plan/EOD независимо от потребителей. MD не ждёт ACK
модели, consumer не владеет MD writer lock/namespace и не может редактировать канон.
Отдельные ACL, namespace, model/config/context-profile hashes и собственные
checkpoint/state каждой модели. State и last consumed stream ID коммитятся вместе;
после restart strict dedup, нельзя повторять модельные эффекты или перескакивать
через gap. Разные модели не делят mutable position или cursor.

Контекст задаётся профилем, не изменением шлюза. Weekday-only выбирает предыдущую
реально состоявшуюся допустимую weekday session; DSVD-aware учитывает разрешённую
состоявшуюся ДСВД. Calendar/test veto и отменённые28–29.11.2026 исключают оба профиля.
Это не today-1. При фактической воскресной ДСВД в другую неделю Monday может брать
Friday для weekday-only и Sunday для DSVD-aware. MD сохраняет допустимые данные
обеих сессий. Профили сравниваются с ALOR только при одинаковых границах и правилах.

Если checkpoint/предыдущая нужная сессия ниже hot floor, необходим verified archive
catchup/reseed либо явный HOLD. Нельзя молча выбирать другую предыдущую сессию.
Archive age90d не гарантирует наличие любой истории: offload receipt/hash обязателен.

Будущее TIMELY_LIVE binding требует durable post-readback publication receipt,
привязанного к dataset, instrument, Plan, точным stream ID/payload hash и instance.
Receipt time — фактическое завершение canonical persist+Lua CAS+reread, не checked_at.
Дополнительно фактическая доставка/допуск consumer должна произойти не позднее
close+2000ms. Ровно2000ms допускается;2001ms — recovery/context only. History/replay/
late REST/WS после deadline не превращаются в LIVE. Clock/time order проверяются.

Текущий source не добавляет такой receipt publisher: confirmed_at остаётся событием
журнала, checked_at — частью исходного Slot. Это ограничение явно закрывает
operational consumer activation, а не ослабляет2s. Receipt отсутствует/не durable →
NOT_LIVE; после restart старое время не mintится. Для11/60 late из последнего accepted
run никакой новой timely qualification не заявлено.

`deploy/finam-md-gateway/continuous-v1/consumer_contract_fixtures.py` и его tests —
исполнимые примеры календаря/границы admission, не production реализации модели.
Перед operational binding нужны собственная реализация receipt/replay/checkpoint,
доказательство actual delivery, source/release/deployment review и разрешение.
