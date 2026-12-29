# REQ-KBD-131 · §8.2 · девять дополнительных наборов

Запуск из hics-files под общей блокировкой QA на чистой интеграционной ревизии.
Зафиксировать SHA ревизии и контрольную сумму APP вместе с результатом.
APP указывает на готовый исполняемый файл с соседним hics-fm-preview.
OUT должен отсутствовать. Родительский каталог нужен на Btrfs или ext4
с поддержкой user xattr. Для проб нужны Bash, GNU coreutils, cmp, findmnt,
Python 3.11+, g++ с C++20, pkg-config, Qt6Quick и Qt6Test, en_US.UTF-8,
bwrap с разрешёнными пространствами имён, /usr/bin/strace с возможностью
трассировки дочерних процессов, tar, zstd и 7z.

```bash
bash qa/keyboard/functional.sh "$APP" "$OUT"
```

| Набор | Сверенная ревизия | Режимы или проверки | Строк PASS |
|---|---|---|---:|
| places-extended | 7d596491 | порядок, панель мест, импорт и фильтр | 5 |
| view-restore | 551775f7 | настройка и повторный запуск | 2 |
| ops-extended | 7d596491 | dismiss, cancel-name, second, partial | 4 |
| storage-auth | ec4a7f60 | FTP, FTPS, SSH agent, фокус Connect и возврат | 5 |
| search-extended | 30a6343d | empty, range, rating, image, content | 5 |
| meta-extended | 551775f7 | restart (move, rename, create, trash), conflicts (replace, merge, replace-folder, replace-all, mixed-replace, mixed-merge) | 4 + 6 |
| archive-extended | 551775f7 | zip, tar.zst, 7z, rar4, rar5, cancel, confirm, extract, temporary, undo, undo-replaced | 11 |
| actions-extended | e2f8d2e7 | отмена, тайм-аут, повтор, сверка argv и завершения процесса | 4 |
| remap-extended | dff6c02b | transfer, reset, restart с общей итоговой строкой | 1 |

Десять последовательных запусков получают отдельные каталоги в OUT.
Имена совпадают с наборами, для meta-extended добавляется суффикс
-restart или -conflicts. Рядом сохраняются stdout (.log), stderr (.stderr)
и общий exits.tsv с кодами дочерних процессов.

Первый ненулевой код останавливает запуск и возвращается вызывающему,
включая 77 при блокировке. Даже при нулевом коде проверяются каталог,
точное содержимое stdout и отсутствие маркеров результата в stderr.
Пропуск, повтор, перестановка или лишняя строка в stdout дают код 1.
Только после сверки всех 47 строк выводится единственная строка
`PASS keyboard functional 9 suites`. Проверять и код обёртки, и эту строку.

Локальная проверка оркестрации с временными подставными сценариями
не запускает Qt и не подтверждает приёмку продукта.

```bash
bash -n qa/keyboard/functional.sh
python3 -B qa/keyboard/functional_test.py
```

## Дополнительные действия

Стадия script:keyboard-workflows использует отдельный пустой путь OUT
и требует рядом с APP собранный hics-fm. Запуск под той же блокировкой QA.

    bash qa/keyboard/functional.sh "$APP" "$OUT" workflows

Сверяются семь строк четырёх наборов — вторичный ключ, Glob и ветка поиска,
создание папки из выделенных файлов с отменой, поиск записи журнала по ID,
Orthodox и Spatial. Проверка SHA приложения и модуля view-more остаётся
обязательной. В stdout выводятся только итоги, диагностические ошибки
проверки сумм остаются в stderr. Для успешного запуска требуется точная
строка PASS keyboard workflows 4 suites и код 0.
