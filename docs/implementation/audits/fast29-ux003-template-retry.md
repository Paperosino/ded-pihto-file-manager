# REQ-UX-003 · Получение каталога шаблонов

База 6030a8fa. Матрица bbf00bcc требует повтор с новыми данными.
qa/keyboard/ops-extended.cpp проверяет выбор клавишами. Тест
model::templates::tests::cancelled_template_picker_stops_stream_and_rejects_late_rows
проверяет поток и доставку без окна. В существующей qa/template-cancel/run.sh
оба запроса читали один каталог. Усилена эта же проба без изменения APP.

| Условие | Действие в APP | Критерий для каждого режима |
|---|---|---|
| Медленное получение | Ctrl+Shift+P, create from template, Return. Перехват read по dev/ino частного user-dirs.dirs | Чтение удерживается более 200 мс от наблюдения Reading. От отправки Return до frameSwapped с видимым templateLoading и доступной отменой 0 < ready_ns ≤ frame_ns ≤ 200000000 |
| Ожидание | Окно остаётся открытым, первый выбор отсутствует | После порога сохранены loading.png и неоднородная область индикатора progress.png при масштабе 1 |
| Отмена | Отдельные запуски с кликом по Cancel и Escape | До освобождения чтения состояние cancelled, фокус списка, редактор закрыт |
| Повтор | Атомарная замена настроек Previous → Current при удержанном старом fd, повтор команды | В фокусе Note.md, нет Previous.md. После освобождения первого чтения Return предлагает Note.md, до выхода из редактора нет сигналов изменения templateChoices. Оба исходника и состав HOME сохранены |

Запуск интегратором из hics-files с готовым APP, g++, Qt6Quick, Qt6Test,
pkg-config, bwrap, findmnt, timeout, Python 3 и Pillow. OUT должен быть
новым каталогом в существующем дисковом родителе.

```bash
bash qa/template-cancel/run.sh "${APP:?}" "${OUT:?}"
```

Обязательны код 0 и ровно по одной строке каждого вида в stdout.
R и F обозначают десятичные целые в границах таблицы.

```text
UX003 templates button ready_ns=R frame_ns=F
PASS template button cancel and retry
UX003 templates escape ready_ns=R frame_ns=F
PASS template escape cancel and retry
```

Локальные проверки прошли:

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-UX-003
bash -n qa/template-cancel/run.sh
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/template-cancel/probe.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
git diff --check
```

Отдельно проверен встроенный анализатор на 12 синтетических входах.
Для каждого режима принят граничный кадр 200 мс, отклонены пустая область,
опоздание на 1 нс, старая конфигурация, лишний файл и изменение старого шаблона.
План диагностический. Сборка и GUI не запускались. Необходимы запуск APP
на интеграционной ревизии и привязка ведущим к плану UX. Время измеряет
сигнал кадра Qt offscreen. Снимок после порога отдельно проверяет отрисовку.
Наблюдение за моделью ограничено выходом из редактора. Прерывание уже
начатого системного чтения и физический вывод на монитор не проверяются.
