# REQ-KBD-131 · §8.2 · восемь дополнительных наборов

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
| ops-extended | 7d596491 | dismiss, cancel-name, second, partial | 4 |
| storage-auth | ec4a7f60 | FTP, FTPS, SSH agent, фокус Connect и возврат | 5 |
| search-extended | 30a6343d | empty, range, rating, image, content | 5 |
| meta-extended | 80af4fff | restart (move, rename, create, trash), conflicts (replace, merge) | 4 + 2 |
| archive-extended | 6117c61d | zip, tar.zst, 7z, rar4, rar5, cancel, confirm, extract, temporary, undo | 10 |
| actions-extended | e2f8d2e7 | отмена, тайм-аут, повтор, сверка argv и завершения процесса | 4 |
| remap-extended | dff6c02b | transfer, reset, restart с общей итоговой строкой | 1 |

Девять последовательных запусков получают отдельные каталоги в OUT.
Имена совпадают с наборами, для meta-extended добавляется суффикс
-restart или -conflicts. Рядом сохраняются stdout (.log), stderr (.stderr)
и общий exits.tsv с кодами дочерних процессов.

Первый ненулевой код останавливает запуск и возвращается вызывающему,
включая 77 при блокировке. Даже при нулевом коде проверяются каталог,
точное содержимое stdout и отсутствие маркеров результата в stderr.
Пропуск, повтор, перестановка или лишняя строка в stdout дают код 1.
Только после сверки всех 40 строк выводится единственная строка
`PASS keyboard functional 8 suites`. Проверять и код обёртки, и эту строку.

Локальная проверка оркестрации с временными подставными сценариями
не запускает Qt и не подтверждает приёмку продукта.

```bash
bash -n qa/keyboard/functional.sh
python3 -B qa/keyboard/functional_test.py
```
