# REQ-KBD-001 · §13 №122 · копирование списка ошибок

База 0887c006. В docs/spec/14-keyboard.md:864 указана команда Ctrl+Alt+Shift+C в диалоге. В tests/keyboard/EXCEPTIONS.md:30 оставался пробел с несколькими ошибками. Прежняя partial в ops-extended открывала отчёт с одним отказом и нажимала кнопку.

В CopyReportDialog кнопка и сочетание вызывают copyErrorList. Сочетание работает при открытом диалоге с фокусом и непустом списке, без автоповтора. Сообщение об отказе публикации доступно и на странице результатов. Активная страница и фильтр не определяют состав списка.

В copy_controller.rs обработка нового отчёта и загрузка сохранённого уже готовят reportErrors вне GUI до доставки результата. Используется этот путь. В обработчике клавиши нет обхода JSON или чтения файлов. Владелец cutLifecycle.copyReportErrors публикует text/plain через существующий механизм билетов и проверяет владение. Это штатная публикация в потоке Qt.

## Граница данных

Причины и сводка из сохранённого JSON могут содержать произвольный текст. Для буфера copy_job.rs пропускает точные совпадения с фиксированными переводами причин и известными сообщениями VFS. Другие причины, в том числе сообщения на языке, отличающемся от активного, могут заменяться на `[…]`. Полные поля в отчёте и JSON сохранены. Передаются канонические URI исходных файлов, включая имена и пути. Некорректные адреса, адреса с учётными данными и строки с управляющими символами скрываются. Секрет, записанный пользователем в само имя файла, автоматически не распознаётся. Проверяется лимит 4 МиБ до и после замены, без выдачи обрезанного списка.

Тест поздней строки после 201 успешного результата использует реальные переводы вместо произвольного текста и по-прежнему проверяет точное равенство, raw-%FF и отказ при превышении лимита. Добавлена проверка произвольной сводки, URI с учётными данными, поддельной строки, предупреждения, порядка и отмены.

## Доступные проверки

Из hics-files прошли

```bash
bash -n qa/keyboard/ops-extended.sh
clang-format --dry-run --Werror qa/keyboard/ops-extended.cpp
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/ops-extended.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
rustfmt --edition 2024 --config skip_children=true --check crates/hics-fm-qt/src/copy_job.rs
python3 -B -c 'import subprocess; data=subprocess.check_output(["/usr/lib/qt6/bin/qmlformat","qml/Hics/Files/CopyReportDialog.qml"]); assert data.strip() and b"Ctrl+Alt+Shift+C" in data'
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");issues=g["check_assertion_messages"]();print(*issues,sep="\n");sys.exit(bool(issues))'
git diff --cached --check
```

Qt 6.12.1. Синтетически проверены prepare и verify в обоих режимах partial и errors с копированием разрешённых файлов через shutil.copyfile. Проверка отвергла каждое лишнее назначение запрещённого файла и подмену содержимого 01.bin. Проверка REQ-TEST-006 выявила 0 пропущенных сообщений. HicsFileManager.qml, functional, реестр, протоколы и список исключений не менялись.

## Заявка интегратору

Локально Rust-тесты и GUI не запускались. На одной интеграционной ревизии из hics-files под штатной блокировкой QA с дисковым TMPDIR, сборкой приложения, bwrap, g++, pkg-config, Qt6Quick, Qt6Test и Python 3 выполнить

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked --offline -p hics-fm-qt --lib error_export_
cargo test --locked --offline -p hics-fm-qt --lib nfs_metadata_strict_report_roundtrip
out=$(mktemp -d "$TMPDIR/kbd122.XXXXXXXX")
git rev-parse HEAD > "$out/revision"
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
bash qa/keyboard/ops-extended.sh "$app" "$out/kbd122" errors | tee "$out/kbd122.log"
grep -Fxq 'PASS keyboard ops errors and disk evidence' "$out/kbd122.log"
bash qa/keyboard/ops-extended.sh "$app" "$out/previous"
for lang in ru en; do
    HICS_FM_UI_LANGUAGE="$lang" HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_REPORT=1 HICS_FM_SMOKE_ERROR_EXPORT=1 python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-errors.png"
done
```

Ожидаются два теста error_export_ и один NFS. В режиме errors требуются EACCES на 05.bin и 07.bin, восемь независимых копий, две ошибки без пропусков. Проба читает QClipboard после сочетания в сводке, затем ищет 05.bin, проверяет одну строку результата, копирует поисковый запрос обычным Ctrl+C и повторяет сочетание. В обоих случаях должны быть обе ошибки с непустыми причинами ровно по одному разу, без списка URL. Первый Escape очищает фильтр, второй закрывает отчёт. После закрытия повторное сочетание не должно менять буфер. Сохранить kbd122/errors.log и общий вывод. Если запрещена работа bwrap или права обходятся, результат не засчитывается.

Qt offscreen использует настоящий QClipboard внутри изолированного приложения. Передача в другой клиент Wayland и физическая клавиатура здесь не проверяются. Новый режим запускается отдельно. Регистрация в общей палитре команд, изменение общей матрицы и присвоение met не выполнялись.
