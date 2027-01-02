# REQ-KBD-131 · Боковая панель просмотра в колонках

База 862b2a6c. REQ-THM-154 уже принят. Эта проба дополняет покрытие
REQ-KBD-131, без переприёмки THM. В application.cpp smoke режимов
переключает columnsPreviewToggle указателем. В qa/keyboard/preview.cpp
Space проверяет модальное окно. Здесь задействована панель ColumnsView.

В свежем профиле Ctrl+3 открывает колонки. Home, Down и Up должны показать
a.txt, b.txt и снова a.txt. Эталонные строки заданы отдельно от модели.
На каждом шаге сверяются путь курсора и превью, имя, совпадение непустых
снимков источника, текст и доступное после обрезки место для текста.
Модальный QuickView должен оставаться закрытым. Tab переводит фокус
на кнопку панели. Первый Space убирает панель и сбрасывает снимок,
сохраняя курсор. Второй возвращает текст текущего файла. Tab должен
передать фокус самому текстовому полю с прежним содержимым.

Команда из hics-files под qa.lock интегратора, новый каталог на диске

```bash
bash qa/keyboard/sidebar-preview.sh "$APP" "$OUT/sidebar-preview"
```

APP и соседний hics-fm-preview одной сборки, g++ C++17, Qt6Quick,
Qt6Test через pkg-config, findmnt, Python 3 и bwrap. Нужен код 0,
PASS sidebar-preview, отсутствие сообщений hics-fm-qml и Ambiguous shortcut.
Сохранить inputs.sha256, sidebar-preview.log, first.png, second.png,
focused.png. При отказе внутри сценария проба пытается записать failure.png.

Локально python3 -B сверил семь имён объектов QML, Ctrl+3 и обе пары
имя/текст, проверил отсутствие прямых вызовов смены фокуса, изменения
свойств, invokeMethod, mouseClick и qFatal. Патч проверен git diff --cached --check.
Сборка и GUI оставлены интегратору. Только en_US, offscreen, текст.
Не проверяются прямые сочетания Ctrl+4 и Ctrl+Alt+O из docs/spec/14-keyboard.md,
время кадра JPEG и запуск внешних процессов. Статусы не менялись.
