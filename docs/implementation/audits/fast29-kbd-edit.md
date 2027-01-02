# REQ-KBD-001 · редактирование запроса отчёта и пресетов переименования

База e3904a9c. Проверяем эквивалент действий мышью по §14, включая работу
редактора, результат действия и возврат фокуса. Центральная карта не менялась.

## Поиск в отчёте

Кнопка copyReportClearSearch вызывалась мышью в application.cpp.
В ops-extended errors уже были Ctrl+F, Ctrl+C, экспорт обеих ошибок при
активном фильтре и Escape. Они не проверяли доступность кнопки Clear через
Tab и Space, вырезание и две последовательные вставки после полной очистки.

TextPasteMenu может изменить выделение вызовом editor.remove, FilenamePastePolicy
работает с текстовым редактором через del и insert. CopyReportDialog связывал
таймер с textEdited, а searchPending сравнивал запрос со свойством text. Теперь
источником обновления служит изменение самого text при видимых результатах вне
IME-композиции. Явный loadPage по-прежнему останавливает таймер, закрытие
отменяет поиск. Наблюдавшегося зависания на конкретной сборке не утверждаем.

Ветка errors после экспорта двух ошибок заново выделяет 05.bin. Ctrl+X должен
подменить полный экспорт строкой 05.bin и вернуть десять результатов.
Ctrl+V оставляет один URI file:///work/home/05.bin. Tab и Space на Clear
возвращают фокус в поиск и десять результатов. Повторный Ctrl+V восстанавливает
одну строку. На каждом шаге сверяются текст, фокус, готовность страницы, счётчик
и строки ответа, число элементов видимого списка. Ctrl+Alt+Shift+C снова
экспортирует обе причины. Сохранены Escape и контроль файлов после выхода.
Ветка partial из ce1e3816 не включена в эту дельту. git apply --check для её
изменений в ops-extended.cpp прошёл поверх текущих правок.

## Массовое переименование

smoke_batch_rename.inc уже проверяет сохранение и импорт пресета клавишами,
а batch-presets без дополнительного аргумента применяет нумерацию.
Новый вариант manage проходит до изменения начального номера с 4 на 5.
В поле имени Ctrl+A и Ctrl+X очищают edited и отключают сохранение.
Ctrl+V восстанавливает имя. Через Tab, Shift+Tab, стрелки, Space и Enter
сохраняется третий пресет, выбирается исходный Sequence с планом 4.txt и 6.txt,
кнопкой Delete preset удаляется именно он. После выбора edited видимый
план снова содержит 5.txt и 7.txt. Escape возвращает фокус списку.
Проба проверяет исходные inode и байты, два оставшихся имени в config.toml,
первоначальные настройки First и сохранённые параметры edited. Проверка
повторного выбора идёт в одном процессе. Перезапуск здесь не проверяется.

## Передача

Запуск из hics-files на общей сборке с изменённым QML под штатной блокировкой QA.
Нужны дисковый TMPDIR, g++, pkg-config, Qt6Quick, Qt6Test, Python с tomllib,
bwrap, пользовательские пространства имён и реальный EACCES внутри песочницы.

```bash
APP="$CARGO_TARGET_DIR/debug/hics-fm-app"
OUT=$(mktemp -d "$TMPDIR/kbd-edit.XXXXXXXX")
bash qa/keyboard/ops-extended.sh "$APP" "$OUT/report" errors
bash qa/keyboard/batch-presets.sh "$APP" "$OUT/presets" manage
```

При готовом keyboard-extended на том же SHA использовать ops-extended/errors.log
из этого запуска. Помимо нулевого кода и штатного PASS keyboard ops errors and
disk evidence нужна строка в errors.log

```text
verified report edit cut paste Clear rows=1,10,1,10,1 focus=search
```

Для manage требуются rc=0 и строка stdout

```text
PASS keyboard batch-presets manage cut paste save delete reload focus and disk
```

## Локальная проверка

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-KBD-001
for f in batch-presets ops-extended; do
    bash -n "qa/keyboard/$f.sh" || exit 1
    g++ -std=c++17 -Wall -Wextra -Werror -fPIC -fsyntax-only "qa/keyboard/$f.cpp" $(pkg-config --cflags Qt6Quick Qt6Test) || exit 1
done
/usr/lib/qt6/bin/qmlformat qml/Hics/Files/CopyReportDialog.qml
git diff --check
```

Проверки прошли. qmlformat 6.12.1 связан с Qt6Core, вывод 27907 байт.
Проверяющий блок Python принят на двух синтетических наборах apply и manage.
Отклонены оставленный Sequence, изменение First, подмена шага, переименование
до Apply и неверные байты после Apply. GUI и Cargo-тесты не запускались.
Общая приёмка и решение о статусе остаются интегратору.
