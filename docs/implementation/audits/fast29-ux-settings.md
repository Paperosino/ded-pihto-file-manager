# REQ-UX-003 · критерий 10 · настройки и сравнение

База aa5e1298. Пробы gui:PREFERENCES и gui:CONFLICT_DECISIONS проверяют итоговые значения и выбор решения. qa/keyboard/batch-presets.cpp проверяет управление пресетами. Для задержки во время конкретного системного вызова и проверки кадра добавлен qa/ux-settings.

| Режим | Реальное действие и задержка | Проверка повтора |
| --- | --- | --- |
| setting | Палитра singleClickOpen, fsync файла конфигурации перед публикацией | FileView и view.single_click_open включены |
| save | Сохранение пресета edited через Ctrl+Shift+R, fsync | First сохранён, появился edited с шаблоном other-{nn} |
| remove | Удаление First через тот же диалог, fsync | Список в диалоге и ops.rename_presets пусты |
| compare | Вставка в каталог с конфликтом, Compare, statx с AT_STATX_FORCE_SYNC на исходном inode | После отмены пара скрыта, при повторе доступны решение и размеры 3 и 5 байт |

В preferences/persistence.rs запись настройки и изменение списка пресетов повторно проверяют отмену внутри допуска к публикации Document после sync_all. Это покрывает остановку во время записи и синхронизации временного файла. После допуска атомарное переименование и синхронизация каталога завершаются без обещания отката. В BatchRenameDialog кнопка остановки и статус доступны внутри модального окна. В CopyDialog до получения данных кнопка сравнения явно предлагает отмену и вызывает существующую остановку detail_probe. Сравнение читает метаданные, копирование не подтверждается.

## Проверка на интеграционной сборке

Из hics-files под общей блокировкой QA с дисковым TMPDIR, новым каталогом OUT и APP проверяемой ревизии выполнить

```bash
cargo test --locked -p hics-fm-qt --lib preferences::tests::cancelled_preferences_and_presets_keep_committed_policy -- --exact
bash qa/ux-settings/run.sh "$APP" "$OUT"
```

Требуется один пройденный тест Rust. Для каждого режима M строки должны встречаться по одному разу

```text
HELD settings M duration_ns=D
UX003 settings M ready_ns=R frame_ns=F
PASS settings M cancel and retry
```

Проверяются D > 200000000 и 0 < R ≤ F ≤ 200000000. Общий ProgressFrame измеряет от события ввода до кадра со статусом и доступной кнопкой. В OUT/M сохраняются probe.log, loading.png и progress.png для осмотра. Реальный вызов задержан после успешного выполнения в изолированном APP через LD_PRELOAD. Замер относится к программному Qt offscreen с контролируемой задержкой. Для трёх записей сохраняется staged.toml с ожидаемой правкой. Перед разрешением повтора внешний check.py сверяет исходные байты, устройство, inode, ctime и mtime конфигурации, исходных и целевых файлов и отсутствие незавершённых стадий. При завершении проверяет весь TOML и файлы повторно. Нужны bwrap, g++, pkg-config, Qt6Quick, Qt6Test и Python с Pillow и tomllib.

Локально выполнены g++ -fsyntax-only с -Wall -Wextra -Werror, bash -n, ast.parse, Qt 6.12.1 qmlformat, проверки delegate_budget.py, check-interaction-map.py, presentation_contracts.py --compare-base и check_assertion_messages. Порядок QML через inversions совпадает с базой, остаются прежние 1 и 17 отклонений в BatchRenameDialog и CopyDialog соответственно. Cargo test и запуск APP здесь не выполнялись. Запуск и осмотр кадров поручены интегратору. Закладки, прочие настройки, другие диалоги и общая приёмка требования остаются за пределами этих четырёх проб.
