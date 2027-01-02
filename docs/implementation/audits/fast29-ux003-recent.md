# REQ-UX-003 · Критерий 5, только «Недавние»

База aa5e1298. §00-vision требует прогресса и отмены для операций дольше
200 мс. В SearchDialog.showRecent чтение начиналось после открытия окна
(штатная анимация 150 мс), затем searchDelay отсчитывал 200 мс до изменения
видимости, ещё до кадра. Это вывод из кода, без замера GUI.

Теперь запрос запускается при выборе «Недавних», без повторного запуска
в onOpened. Пока отсутствует снимок и запрос занят, в области результатов
показывается штатный LoadingSkeleton с Accessible.ProgressBar и существующим
локализованным текстом для уменьшенного движения. Таймер не дублирует этот
индикатор. Обычный поиск и проверка доступности выбранной строки сохраняют
прежний таймер. Закрытие по-прежнему вызывает search.cancel().

Сохранить script:cancel-recent для частичного XBEL, отсутствующего файла и
перехода в папку. Его smoke_batch_rename.inc подменяет busy после результата
для проверки таймера. recent::tests::recent_cancellation_stops_before_next_read
проверяет обработчик чтения без окна. Ни один не измеряет кадр живого запроса.

| Проверка | Стимул | Обязательное наблюдение |
|---|---|---|
| Начало и кадр | Клик по recentButton широкой боковой панели, первый реальный read recently-used.xbel удержан по dev/ino более 200 мс | От ввода до afterAnimating с видимыми recentLoading и доступной closeSearchDialog, затем frameSwapped. 0 < ready_ns ≤ frame_ns ≤ 200000000 |
| Ожидание | Окно открыто, фокус searchQuery | busy, нет снимка и строки, loading.png, неоднородная область progress.png после порога |
| Остановка | Два отдельных профиля, клик по закрытию или Escape | До освобождения чтения busy снят, фокус списка, нет результатов и сигналов изменения snapshot |
| Повтор | Атомарная замена XBEL Previous.txt → Current.txt. Снова клик при удержании старого чтения, затем освобождение | При штатном одном разрешении индекса повтор ожидает. Старый inode прочитан один раз без следующего чтения до EOF. Ровно одна публикация, имя Current.txt в видимой строке и точный URI в снимке, retry.png. Закрытие возвращает фокус. HOME и новый XBEL сохранены |

Для интегратора из hics-files. Нужен свежий APP с изменённым QML, дисковый
родитель для нового OUT, g++, pkg-config, Qt6Quick, Qt6Test, bwrap, findmnt,
coreutils и Python 3 с Pillow.

```bash
bash qa/recent-progress/run.sh "${APP:?}" "${OUT:?}"
```

Этап script:recent-progress добавить рядом с script:templates-progress в
PRODUCT, commands, MARKERS и ветку контроля времён scripts/cancel_admission.py.
Команда ["bash", "qa/recent-progress/run.sh", binary, out/"recent-progress"].
Код 0, ровно четыре строки stdout в порядке ниже. R, F — десятичные целые
для каждого действия с границами таблицы. Сверить app.sha256 с общей сборкой.

```text
UX003 recent button ready_ns=R frame_ns=F
PASS recent button cancel and retry
UX003 recent escape ready_ns=R frame_ns=F
PASS recent escape cancel and retry
```

Проверено локально:

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-UX-003
bash -n qa/recent-progress/run.sh
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/recent-progress/probe.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
ldd /usr/lib/qt6/bin/qmlformat | grep Qt6Core
test "$(/usr/lib/qt6/bin/qmlformat qml/Hics/Files/SearchDialog.qml | wc -c)" -gt 0
git diff --check
```

Синтетический контроль встроенного валидатора 24/24. В каждом режиме
принята граница 200 мс. Отклонены превышение на 1 нс, ноль, обратное
время, пустые пиксели, старый XBEL, посторонний файл, изменение исходника,
дубль, другое действие, пропуск и перестановка маркеров.

План диагностический. Сборка и GUI у интегратора. Проба измеряет кадр Qt
offscreen с программной отрисовкой. Удерживается возврат из read, прерывание
системного вызова не предполагается. Выделение по шаблону вне этого блока.
