# REQ-PERF-172 и REQ-OPS-132 · буфер квитанций normal

База 93502b91. В сохранённых файлах
/var/tmp/dpfm/integrate-b4a0255c/profile-{1.25,1.5}/bench/state/hics-fm/undo.jsonl
проверены соседство step.done и op.commit, совпадение op и число байтов
двух строк с LF. В первом хвосте 500 пар по 432 байта, во втором 500 по 431.
Это наблюдение формата реальных данных, а не новый замер времени.

Journal::window_receipt_bytes выделял Vec::with_capacity(512) для каждой
подходящей пары. Теперь первый вызов берёт пустой буфер, после успешного
write_records журнал сохраняет очищенный Vec ёмкостью до 4096 байт.
Более длинная запись остаётся разрешённой в пределах исходных лимитов,
её увеличенный буфер не удерживается. Для последовательности из 500 таких
пар одного экземпляра без отказов достаточно одного выделения вместо 500.
Это расчёт для данного буфера, без учёта внутренних аллокаций сериализатора.
Время аллокаций не выделено в профиле. Доказательств, что они объясняют
превышение бюджета, нет. Состав событий, запись, fsync, ротация, валидация,
лимиты и путь отказа прежние. Прямой VFS без журнала не затронут.

Локально проверены два хвоста, rustfmt, git diff --cached --check и
check_assertion_messages (0 bare). Тест window_receipt_keeps_replay_boundaries
сравнивает адрес буфера после первой записи и при кодировании второй пары,
её байты с отдельной сериализацией и прежние границы восстановления.
Сборка, Cargo-тесты, GUI и нагрузка не запускались.

Интегратору, из hics-files на диске с настроенным CARGO_TARGET_DIR

```sh
flock -n /var/tmp/dpfm/qa.lock cargo test --offline --locked -p hics-fm-ops window_receipt_keeps_replay_boundaries
flock -n /var/tmp/dpfm/qa.lock cargo test --offline --locked -p hics-fm-ops journal::retention
flock -n /var/tmp/dpfm/qa.lock cargo test --offline --locked -p hics-fm-backend-local --test copy_window
```

Отдельный замер для локализации затрат. На обеих ревизиях с одинаковым
release-профилем и символами записать стеки CPU F5 в отдельных каталогах.
APP — соответствующий бинарник, OUT — новый частный каталог на диске,
нужен perf с доступом к пользовательским событиям. Включение профилировщика
исключает этот запуск из приёмочной серии.

```sh
flock -n /var/tmp/dpfm/qa.lock perf record -e cycles:u -F 499 --call-graph dwarf -o "$OUT/f5.data" -- bash qa/folder-state/layout.sh "$APP" "$OUT/run" profile-normal >"$OUT/profile.log" 2>&1
perf report -i "$OUT/f5.data" --stdio --children --percent-limit 0.1 >"$OUT/cpu.txt"
python3 -B -c 'import sys,pathlib;sys.path.insert(0,"scripts");from check_copy_durability import verify; print(verify(pathlib.Path(sys.argv[1]).read_text(),0)["wall_ms"])' "$OUT/profile.log"
```

Разделить стеки приложения по сериализации, ротации, обращениям к локальному
VFS и обновлению списка, исключить компилятор и подготовку данных. CPU-сэмплы
не измеряют ожидание диска. Пороги UI 250 мс и прямой batch 120 мс требуют
отдельных штатных серий без профилирования. Статусы не менялись.
