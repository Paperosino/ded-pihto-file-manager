# REQ-KBD-131 и REQ-OPS-143 · поиск по известному op_id

База 551775f7. Отдельная проба использует два синтетических незавершённых mkdir в новом undo.jsonl. ULID отличаются последним знаком. Публичный hics-fm --journal --json читает тот же профиль до и после GUI. Для сверки нужны две операции с одним событием каждая и отсутствие оборванного хвоста.

В RecoveryDialog.qml нет поля фильтра по ULID. Проба ищет команду журнала через Tab, открывает Space, обходит клавиатурным фокусом действия строк. Находит видимую подпись с полным 01D39ZY06FGSCTVN4T2V9PKHFZ и file:///work/home/requested в одной колонке с кнопкой просмотра. Первое Space на ней только запрашивает подтверждение. После проверки confirmId следует Escape. Проверяются возврат фокуса к файлам, побайтовое равенство журнала, экспортов и соседнего файла, отсутствие созданных каталогов. Мышь, программное назначение фокуса и вызов методов QML не используются.

Интегратору нужны APP и публичный бинарник hics-fm той же ревизии, Qt6Quick, Qt6Test, pkg-config, g++, Python 3, bwrap и en_US.UTF-8. Вызов из hics-files с новым каталогом на диске:

```bash
set -eu
out=$(mktemp -d /var/tmp/dpfm/tmp/recovery-keys-XXXXXXXX)
flock -w 900 /var/tmp/dpfm/qa.lock bash qa/keyboard/recovery-keys.sh "$APP" "$out/run" "$(dirname "$APP")/hics-fm"
```

Ожидается код 0 и строка `PASS keyboard journal op_id=01D39ZY06FGSCTVN4T2V9PKHFZ unchanged after Escape`. Проверить profile/journal.png, probe.log, journal.before, profile/before.json и profile/after.json. Это поиск в видимом списке незавершённых записей. Генерация ULID при реальной операции, диагностический tracing, поиск по завершённым операциям и все остальные маршруты требуют отдельных доказательств.

Локально прошли bash -n qa/keyboard/recovery-keys.sh, g++ -fsyntax-only -fPIC qa/keyboard/recovery-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test), python3 -B с runpy для проверки одного допустимого экспорта и пяти отказов на искусственных данных (потеря записи, повтор ID, лишнее событие, оборванный хвост, неожиданный каталог). CLI и GUI не запускались. Изменений общего драйвера functional, матриц и реестра нет.
