# Создание пустого файла — 30.11.2026

Реализован новый пользовательский сценарий из docs/spec/14-keyboard.md
(«Новый файл», Ctrl+Shift+M) и общий inline lifecycle из13§9. Кнопка панели и
ПКМ по фону открывают тот же редактор. По умолчанию «Новый файл.txt» выделен
целиком; Enter/✓ создают, Escape/× отменяют черновик. После успеха выбран
именно созданный файл. Объект не открывается автоматически. Строки ru/en/qps,
QM и глиф note_add проверены. Использованы существующие HICS/M3 контролы.

## Выполнение

VfsBackend.create_file_checked и Mutation::CreateFileChecked используют общий
worker/admission/journal контур. LocalBackend удерживает parent FD, проверяет
его identity и создаёт O_CREAT|O_EXCL|O_NOFOLLOW; существующий regular/dir/link/
FIFO не заменяется и не открывается как содержимое. GUI просит0666 с учётом
процессного umask. Созданный FD проверяется как пустой regular, синхронизируются
файл и parent. Последующие ошибки помечаются Published/Uncertain; очистка по
непроверенному leaf не выполняется. Parent stat/выполнение не блокируют GUI.

Журнал хранит собственный create_file kind и политику, а не mkdir/copy.
Receipt.created_file поступает из backend FD; engine проверяет позднее
наблюдение, UI допускает публикацию результата по owner/serial/generation/
selection revision и точной identity. Консервативная recovery не повторяет и
не удаляет файл после неопределённого исхода. Новая операция пока без Undo.

## Доказательства и границы

- Пять новых Rust tests PASS: zero/subset permissions, raw bytes parent/name,
  конфликт regular/dir/dangling/FIFO, parent precondition, cancellation, journal
  policy/kind/receipt, синтетические postpublication replacement/Published и
  begin-only/step-durable crash windows. Это не power-loss испытания.
- Actual-app controlled Qt input: en normal и ru narrow, по два случая —
  Ctrl+Shift+M/Enter и ПКМ/Escape/три конфликта/ПКМ/✓. Четыре первых случая PASS;
  финальные два ru narrow повторены после сборки и gates. Python независимо
  проверяет raw namespace, inode, payload, нулевой размер, mode0640 при child
  umask027, source identity результата и begin/step/commit(bytes=0).
- Escape отдельно остановлен marker barrier: до продолжения Python проверяет
  отсутствие файловых изменений и записей журнала. Конфликты допускают только
  честные Begin/Abort; Step/Commit у них запрещены.
- Итог: 783 libtest ok, fmt, strict Clippy, requirements/translations/motion/
  contrast/symbols и diff check PASS. Пять прежних SKIPPED helper messages
  остаются ограничением покрытия. Кадры EN/RU просмотрены.

Native hardware/композиторный ввод, IME, все представления/split и GUI parent
с не-UTF-8 байтами отдельно не доказаны. Backend raw-byte parent/name проверены.
Undo, шаблоны документов и полное выполнение ТЗ не заявлены. Статусы met не повышены.

App SHA256: f1b35686b6ffb3482471bad02a89f3ce18166f1b9ecfa376b677ab3b44d40cae
Evidence: /var/tmp/dpfm/evidence-create-file-20261130/.
