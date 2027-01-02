# REQ-KBD-131 и REQ-OPS-140 — пакетное переименование с клавиатуры

База 862b2a6c. В docs/spec/01-competitive-analysis.md REQ-KBD-131 охватывает весь §8.2, REQ-OPS-140 — грамматику переименования. Существующая проба rename.cpp с doc## не проверяет исправление диапазона и перестановку групп. Добавлены отдельные qa/keyboard/batch-pattern.* без изменений functional и реестра.

Оба профиля начинают с 12-alpha.txt и 34-bravo.bin. Ctrl+A и Ctrl+Shift+R открывают BatchRenameDialog. Драйвер посылает только клавиши в окно. Для ошибочного ввода нужны диагностика и недоступность применения. После исправления проверяются обе пары имён в области предпросмотра.

| Профиль | Ошибка | Исправление | Ожидаемые имена | Применение |
|---|---|---|---|---|
| range | `{name:6-4}` | `{name:4-6}-{n:03}` | alp-001.txt, bra-002.bin | Enter |
| regex | `(` | `([0-9]+)-([a-z]+)` и `${2}-${1}` | alpha-12.txt, bravo-34.bin | Space на Apply |

Для regex используются Shift+Tab, Down, Tab и Space для выбора режима и включения Regular expression. После применения Escape закрывает оставшийся открытым диалог. Один Ctrl+Z в панели должен восстановить оба имени и сделать доступным Redo.

Внешний процесс сверяет содержимое каталога, байты, устройство, inode и число ссылок на этапах invalid, preview, applied, restored и после выхода. До подтверждения журнал должен быть пуст. По engine/batch.rs для двух имён ожидаются batch.begin, два batch.plan с исходными и целевыми URI, batch.ready, четыре step.done и op.commit с items=2. Undo сохраняет прямую запись и добавляет ровно одну обратную группу с новым op и ссылкой undo_of.

## Локальные проверки из hics-files

Прошли три теста анализатора на синтетических записях и дисковых файлах, включая обрыв, лишнюю группу, неверную связь, раннюю запись и замену inode. Синтаксис Bash и C++ проверен без запуска приложения.

```bash
python3 -B qa/keyboard/batch-pattern.test.py
bash -n qa/keyboard/batch-pattern.sh
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/batch-pattern.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
git diff --cached --check
git diff --exit-code 862b2a6c -- 'qa/keyboard/functional*'
```

## Заявка интегратору

Из hics-files под штатной блокировкой QA с release той же интеграционной ревизии, локальными зависимостями Cargo, g++, pkg-config, Qt6Quick, Qt6Test, Python 3 и bwrap на диске выполнить

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --offline --locked -p hics-fm-core --lib grammar_twenty_rules_and_invalid_ranges
cargo test --offline --locked -p hics-fm-core --lib literal_and_regex_groups
app="$CARGO_TARGET_DIR/release/hics-fm-app"
out=$(mktemp -d "$TMPDIR/batch-pattern-XXXXXXXX")
bash qa/keyboard/batch-pattern.sh "$app" "$out/evidence"
```

Ожидается по одному выполненному тесту Cargo на фильтр, код выхода 0 и в evidence/range.log и evidence/regex.log по четыре CHECK в указанном порядке и по одной строке PASS keyboard batch-pattern <профиль> preview apply undo без ошибок QML. Сохранить оба журнала и SHA приложения. Локально Cargo-тесты и GUI не запускались. QTest offscreen не проверяет физическую клавиатуру и Wayland. Эти два случая не покрывают весь §8.2 и все 20 правил. Статус met не присваивался.
