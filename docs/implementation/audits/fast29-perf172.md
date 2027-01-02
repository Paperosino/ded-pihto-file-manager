# REQ-PERF-172 · F5 normal, 5000 × 4096 байт

На ef435181 в qa/folder-state/layout.cpp шаг 6 запускает таймер перед
copyStart. Шаг 7 проверяет завершение копирования и canUndo на тике 20 мс.
В crates/hics-fm-qt/src/copy_controller.rs:717–723 терминальный snapshot
и сброс busy предшествуют directory_changed. Опрос может захватить часть
обновления, но готовности B не требует. Оснований менять представление или
OPS-135 по одному превышению 250 мс нет.

Только профиль profile-normal с HICS_F5_STAGES=1 пишет дополнительную трассу.
В ней poll фиксируется при первой успешной проверке задания до вывода лога.
Дальше проба ждёт окончания обновления B и 5001 записи с учётом исходного
second. Разбор требует refreshApplied с таким числом записей, исходную проверку
байтов, 79 окон, прогресс и проверку fsync normal. Без флага прежний замер
заканчивается в исходной точке. Код копирования, долговечность и журнал не менялись.

В JSON сумма click_to_busy_ns, busy_to_terminal_ns, terminal_to_idle_ns
и idle_to_poll_ns даёт время до poll. В последнем интервале возможны обработка
сигналов и ожидание тика. poll_to_observed_ns включает дискретность опроса.
refreshing охватывает ожидание и применение, applied измеряет интервал
refreshAboutToApply → refreshApplied. Вложенные интервалы нельзя суммировать
с busy. Прерванные применения учтены отдельно. Отметки прогресса и последнего
полного применения отсчитываются от клика. Это наблюдения GUI, без оценки
чистого CPU, точных границ операций рабочего потока и показа кадра.

Локально прошли 5 синтетических тестов этапов и 13 тестов профиля, синтаксис
C++ и bash, проверка diff.

```sh
python3 -B scripts/test-f5-stages.py
python3 -B scripts/test-copy-perf.py
bash -n qa/folder-state/layout.sh
g++ -Wall -Wextra -Werror -fPIC -fsyntax-only qa/folder-state/layout.cpp $(pkg-config --cflags Qt6Quick Qt6Test Qt6DBus)
git diff --cached --check
```

Интегратору из hics-files на Wayland с OpenGL и Qt6Quick, Qt6Test, Qt6DBus,
g++, dbus-run-session. APP указывает на бинарник hics-fm-app проверяемой
ревизии. Для второго масштаба повторить в новом каталоге с 1.5.

```sh
out=$(mktemp -d /var/tmp/dpfm/perf172.XXXXXXXX) &&
flock -n /var/tmp/dpfm/qa.lock env HICS_F5_STAGES=1 HICS_F5_SCALE=1.25 \
  HICS_F5_WAYLAND_SOCKET="$(realpath "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}")" \
  bash qa/folder-state/layout.sh "$APP" "$out/run" profile-normal >"$out/run.log" 2>&1 &&
python3 -B scripts/f5_stages.py "$out/run.log" >"$out/stages.json"
```

GUI, сборку приложения и нагрузку здесь не запускали. Диагностика не заменяет
штатную серию scripts/f5_journal_series.py без HICS_F5_STAGES на целевом
стенде. Причина превышения и выполнение бюджета 250 мс остаются открытыми.

## cf382 · повторный разбор двух журналов интегратора

На fcef301b профиль 1.25 воспроизводил unexpected F5 stage scan.
FileView.qml:1851–1855 при сбросе refreshing синхронно вызывает flushRefresh.
В refresh.rs:176,480 следующее обновление может начаться до возврата из
уведомления. Проба читает текущее свойство. После applied она видит вложенный
scan и затем ещё один scan от внешнего уведомления. Разрешена только соседняя
пара после applied с неизменным числом записей на всех трёх метках. Время
делится по первому scan без двойного учёта. Проверки verify(log, 0) сохранены.

| Масштаб | wall_ms | busy → terminal, мс | Применение в busy, мс | poll → B, мс | Повторные старты |
|---|---:|---:|---:|---:|---:|
| 1.25 | 3190 | 3166.09 | 19.10 | 2355.91 | 1 |
| 1.5 | 3052 | 3030.96 | 22.23 | 1275.58 | 0 |

Оба исходных замера превышают 250 мс уже до снятия busy. Из времени
применения строк нельзя вывести стоимость фоновой конкуренции за диск.
Новых запусков GUI, Cargo или нагрузки не было. Статус met не подтверждён.

Прошли 6 тестов разбора этапов, 13 тестов профиля, оба реальных журнала.

```sh
python3 -B scripts/test-f5-stages.py
python3 -B scripts/test-copy-perf.py
for scale in 1.25 1.5; do
  python3 -B scripts/f5_stages.py "/var/tmp/dpfm/integrate-b4a0255c/profile-$scale.log" || exit 1
done
git diff --cached --check
```
