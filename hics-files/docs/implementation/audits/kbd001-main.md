# REQ-KBD-001 · функции окна

Норма §14, строка 77 — «Ни одна функция MUST NOT быть доступна только мышью».
Граница — наблюдаемый результат действия. Обработчики жестов не обязаны синтезировать
события мыши. Для общего обработчика существенны входные URI, выбор, состояние и получатель.
Снимок kbd125 относится к исходному порядку строк до добавления фокуса подсказок.
Карты kbd001-controls.md, kbd001-drop.md и kbd001-view.md дополняют эту таблицу.
Предложения дополнительных проверок в них сами по себе не расширяют норму.

| Кандидат анализа | Доступ с клавиатуры и граница эквивалентности |
|---|---|
| AclEditorDialog.setBit | Фокус на том же бите, Space. controls/acl-bits проверяет последствия переключения. |
| BatchRenameDialog | Загрузка шаблона, выбор, счётчик и переключатели используют те же контролы. Сопоставлять с controls и шестью шаблонами kbd161. |
| FilterBar.applyNow | Из needle по Tab на filterCase, Space меняет checked и вызывает applyNow. Возврат по Shift+Tab. |
| FolderPlaceholder и SearchDialog.onPrimaryRequested | Первичная и дополнительная кнопки EmptyState активируются с клавиатуры. Выбор openBranch или recent зависит от состояния поиска, а не от устройства ввода. |
| SearchDialog.offerFileDrag | Активация результата вызывает reveal. Для файлов после раскрытия доступен Ctrl+C по выделенному URI. Это не проверка передачи во внешнее приложение, принимающее только DnD. |
| HicsFileManager.pinFavorite и patternOption | ToolbarButton, Tab и Space на том же контроле. |
| selectionMenu.launch, chooseMode, showTelemetryWhenClosed, requestDragOpenFolderMs, requestHoverPreview, requestReduceMotion, requestHighContrast, UiScale | Меню, стрелки и Enter вызывают тот же triggered. Отложенное открытие после закрытия меню общее. Для выбора поставщика есть отдельное наблюдение kbd168. |
| activateRow, activateRowWithGesture, pasteFiles | Enter в соответствующем виде и Ctrl+V в активной панели. kbd178 сравнивает указатель и клавиатуру для конкретных URI. |
| openPlaceInNewTab | Сигнал панели мест и общий обработчик нового адреса. Проверки путей, истории и возврата в kbd179. |
| foldGroup, groupBy | Пункты меню, стрелки и Enter, см. также kbd001-view.md. |
| stopArchive, preferencesRetry | Фокус на кнопке и Space вызывают тот же останов или initialize. |
| searchPrefix | F3 и Shift+F3, Ctrl+G и Ctrl+Shift+G проходят через FileView. |
| dropList, dropOrigin, freezeDrop, getDataAsString, startTransfer | Карта kbd001-drop.md. Для переноса адреса между окнами сравнивать именно открытие в целевом окне, а не Ctrl+T в исходном. |

## Сверка на APP 96fff094, CLI 9fed8807

* kbd183 и kbd185 — qa/keyboard/diagnostic.sh с испорченным профилем версии 999.
  Tab дошёл до сообщения без наведения. Видимый текст совпал с описанием QAccessible.
  При выходе по Tab подсказка исчезла, Shift+Tab вернул фокус. На details.png после
  анимации текст читаем, фон и рамка разделены. kbd182 на предыдущем варианте
  показал системную подсказку. Применён MetadataTip без ограничения восемью строками.
* kbd184 — recovery-keys сохранил запись после Escape, search-pages сравнил клавиатуру
  и указатель на 1000+1 результатах, view-more проверил secondary, glob и branch,
  в том числе изменение состава списка через filterCase. fileview-pairs подтвердил
  одинаковые URI выделения, меню, просмотра и дочерней папки. middle-tab прошёл
  list, columns, tree и gallery. У всех пяти команд код 0 в журнале сервиса.
* Проверка сообщения настроек не моделирует ошибку вставки или восстановления.
  В этих местах фокус доступен только при усечении. В поиске используется фокус
  строки результата. Остальные открытые пункты карт не засчитывались автоматически.
