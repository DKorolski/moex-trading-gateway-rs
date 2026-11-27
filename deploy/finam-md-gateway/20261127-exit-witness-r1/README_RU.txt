FINAM MD-only exit-witness R1 — SOURCE CORRECTION CANDIDATE, 27.11.2026

НЕ deployment package, НЕ новая execution authority и НЕ изменение принятого R0.
Предлагаемый новый namespace md-gateway-20261127-r1; R0 уже использован и не может
переармироваться. Exact-date contract здесь — candidate input, не допуск к запуску.
Для исполнения нужны отдельная приёмка, native qualification и разрешение владельца.
Rust source bb6ccc96690e09d50897a2a55ccd4b36feaece3d и production ELF SHA
4f02d2ebdfcb5c86190af1e445dbc26017d1727f48d54d06f1ae310b886906e6 не меняются.

Установленный R0 10:37–11:21:30 отработал по данным: по 43 полных наблюдённых WS M1
и 4 M10 на инструмент, auth generations 1..4, без source/security HOLD и transport
loss. Но его строгая итоговая проверка остаётся HOLD_OR_PARTIAL: после STOP manager
утратил ExecMainPID, invocation и exit time; persisted empty witnesses не связались
с exit identity. Это также обнулило actual_end в старой сводке и ошибочно дало 0 M1.
Исходные ZIP, result.json, журнал, Redis snapshot и STOP evidence НЕ переписаны.

Минимальная коррекция:
1. По одному ExecStopPost=!/usr/bin/python3 .../exit_witness.py ROLE для MD/Redis.
   Префикс ! меняет только User/Group для этого hook: root, но всё ещё cap0/NNP1,
   ProtectSystem=strict, остальные namespaces/resource limits сохраняются. Это НЕ
   full-privilege префикс +. Единственное новое writable место — root700 DATA/exit.
   Основные UID999/redis, ELF, credentials, Redis, source/recovery/strategy неизменны.
2. Hook проверяет root/self ControlPID/own cgroup, boot, frozen timing, package/unit
   pins, intent, ранее закреплённый owner и start eligibility. Читает фактические
   systemd SERVICE_RESULT/EXIT_CODE/EXIT_STATUS и manager exit fields до GC.
   Не читает credentials, не ходит в FINAM/Redis, не посылает signals и не стартует
   сервисы. Root0600 receipt записывается O_EXCL + file/parent fsync + exact reread.
   Используется существующий bounded record; ошибки/timeout не превращаются в PASS.
3. Receipt сам НЕ доказывает пустоту subtree: hook в этот момент ещё выполняется.
   Root STOP collector отдельно проверяет no-job/MainPID/ControlPID/cgroup.events
   после завершения hook и связывает pre-H empty witness с SHA точного exit receipt.
   Отсутствие receipt не мешает safety dispatch, snapshot или остановке второго
   ресурса, но запрещает qualification. Независимые emergency/finish остаются.
4. Сводка независимо перечитывает/перепроверяет root evidence. Raw manager state
   сохраняется отдельно от exit_facts, не заполняется задним числом. При неизвестном
   exit bound наблюдённые метрики null + retained counts, а не фиктивные нули.
   Nonzero/forced/late/foreign/missing/changed receipt, hook failure, late/missing
   empty witness не дают bounded credit. Post-H rescue не повышает результат.

Сохранены один consumed attempt, стартовые caller/in-unit fences, H=T+45min,
STOP T+44:30, emergency T+44:55, запрет retries/adoption/rollover и старые контуры.
CollectMode=inactive закреплён явно, чтобы failure самого post hook не выгружался
как успешное завершение. Не подменяем exit evidence последующим текстовым журналом.
Прежний reconnect-label P2 не входит в эту узкую коррекцию.

Проверки: прежние 76 случаев сохранены с расширенным synthetic exit fixture;
новые targeted cases проверяют GC, identity, permissions boundary, environment,
causality, failed persist/reread, missing/foreign/changed/late receipts и safety.
Fixture root reader и manager/provider операции под mocks. Linux syntax и cap0
filesystem probe не доказывают фактический ExecStopPost lifecycle.

Следующая необходимая проверка после source review/разрешения: изолированный native
systemd dummy success/failure/timeout/GC с этими units/helper, без FINAM/реальных
ключей/host mounts и без изменения установленных контуров. Никакого нового gateway,
paper execution или recovery framework для этого дефекта не требуется.

Первичные systemd255 контракты:
https://www.freedesktop.org/software/systemd/man/255/systemd.service.html#ExecStopPost=
https://www.freedesktop.org/software/systemd/man/255/systemd.service.html#Command%20lines
https://www.freedesktop.org/software/systemd/man/255/systemd.unit.html#Unit%20Garbage%20Collection
