# REQ-KBD-001 · §13 №102 · повтор действия над файлом

База df854f2347d538a40186b146f097fcb1c719aaa3. В docs/spec/14-keyboard.md
для точки перечислены trash, copy и rename. FileView запоминает код
действия для своего вида в режиме Vim. Объекты выбираются заново в момент
нажатия. Точка вызывает dispatchRowAction с обычными ограничениями реестра.

- copy записывается по filesCopiedToClipboard после публикации буфера.
- rename записывается по renameCommitted при изменении URI. Точка
  открывает редактор для одного текущего объекта. Новое имя задаёт пользователь.
- trash записывается после принятого этим видом запроса корзины при
  trashDone == trashTotal > 0 без ошибки. Общий сигнал завершения удаления
  сам по себе недостаточен. Для выделения всех сохраняется штатный диалог.
  Начало копирования или переименования снимает предыдущий повтор корзины.
- При выходе из Vim или области bandAvailable повтор сбрасывается.
  Автоповтор клавиши, отсутствие выделения, префикс, счётчик, IME и занятая
  модель не запускают повтор. Действия над путями из предыдущей операции
  не воспроизводятся.

## Локальные проверки

- `bash -n qa/keyboard/vim-dot.sh`
- `g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/vim-dot.cpp $(pkg-config --cflags Qt6Quick Qt6Test)`
- `/usr/lib/qt6/bin/qmlformat qml/Hics/Files/FileView.qml | wc -c` с pipefail дал 217901 байт.
- `python3 -B -c 'import runpy; print(len(runpy.run_path("scripts/check-qml-order.py")["inversions"]("qml/Hics/Files/FileView.qml")))'`.
  Сравнение полных списков inversions с временной копией FileView из
  df854f23 показало равенство. Исторические 244 нарушения остались.
- Изолированная проверка JS из vimKey и трёх обработчиков на подставной
  модели прошла 10 случаев, включая незапрошенное и частичное удаление,
  выбор нескольких объектов для rename, пустое выделение, автоповтор и занятый буфер.
- `git diff --cached --check`.

## Живая проверка у интегратора

Для собранной ревизии APP нужны Qt6Quick, Qt6Test, g++, bwrap.

```bash
out=$(mktemp -d /var/tmp/dpfm/tmp/vim-dot-XXXXXXXX)
flock -w 900 /var/tmp/dpfm/qa.lock bash qa/keyboard/vim-dot.sh "$APP" "$out/run"
```

Код 0 и ровно одна строка `PASS vim-dot copy rename trash autorepeat undo`.
В изолированном профиле проверяются URL и флаг копирования для a и b,
переименования a → x и b → y с сохранением байтов, перемещение c и x
в корзину, запрет удержанной точки и восстановление только x по Ctrl+Z.
GUI здесь не запускался. Нужна живая проверка до изменения строки 102
матрицы. Статус met не присваивался.
