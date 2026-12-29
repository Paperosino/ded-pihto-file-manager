# REQ-KBD-131 · действие №118 · пересчёт миниатюр

База 2fba810d. docs/spec/14-keyboard.md:860 задаёт Ctrl+Alt+R.
В HicsFileManager.qml:6765 на этой базе сочетание ещё назначено view.rename.
Проба требует интеграции изменения PreviewModel.refreshThumbnail и сигнала
FileView.refreshVisibleThumbnails() из ветки ведущего. Код продукта не менялся.

Использованы цвета, геометрия PNG, профиль OpenGL и девять точек на каждую
миниатюру из qa/atlas/application. Сжатие PNG отключено для равенства длин.
На активном FileView оставлено непустое выделение, чтобы условие старой
команды переименования не маскировало конфликт. Проба считывает кадры
grabWindow по координатам видимых listCachedThumbnail или gridCachedThumbnail
с проверкой entryId и DPR. Допуск RGB равен единице, альфа строго 255.

После before.png красный a.png перезаписывается через общую карту файла.
Время изменения восстанавливается с наносекундами. Дескриптор остаётся
открытым до проверки. В stale.png должны остаться красные пиксели при уже
зелёном файле. Затем только QTest отправляет Ctrl+Alt+R. Требуется один сигнал
обновления и зелёные пиксели в after.png. Синий b.png остаётся синим во всех
трёх кадрах. Проверяются отсутствие открытия batchRenameDialog, изменений
renamingEntry, редактора и потери фокуса. После выхода дополнительно сверяются
устройство, inode, размер, mtime и полные байты обоих файлов. Проба не
утверждает неизменность ctime или отсутствие всех событий наблюдателя.

Локально прошли синтаксис bash и C++, git diff --cached --check и отдельная
дисковая проверка трёх PNG по 12420 байт с перезаписью mmap и восстановлением
mtime через os.utime. GUI, сборку приложения и Cargo-тесты не запускал.

```sh
bash -n qa/keyboard/refresh-thumbnails.sh
g++ -std=c++23 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/refresh-thumbnails.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
```

Интегратору из hics-files с APP на объединённой ревизии и доступными
ImageMagick, Qt6Quick, Qt6Test, g++, pkg-config и Mesa OpenGL offscreen

```sh
out="/var/tmp/dpfm/refresh-thumbnails-$(git rev-parse --short HEAD)-$$"
flock -n /var/tmp/dpfm/qa.lock bash qa/keyboard/refresh-thumbnails.sh "$APP" "$out"
```

Сохранить app.log, три кадра и оба .stat. Код 18 означает нарушение
предусловия устаревшей миниатюры, 19 — отсутствие ожидаемого сигнала,
20 — провал после сочетания. Без прогона приёмка открыта.
