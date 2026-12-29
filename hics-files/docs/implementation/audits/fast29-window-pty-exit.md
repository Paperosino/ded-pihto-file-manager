# REQ-KBD-131 · терминал без мыши · 5673c54d

ТЗ §8.2 и docs/spec/14-keyboard.md §§3.4, 13 №71. Это частичная проверка
доступности, она не закрывает остальные сценарии §8.2.

При пустом terminalPanel палитра всё ещё запускает терминал. В исходной
панели все сочетания забирает дисплей, а кнопка скрытия недоступна с
клавиатуры. Теперь только при пустой привязке F6 переводит фокус на кнопку.
На кнопке Escape возвращает ввод оболочке, Enter скрывает панель, сохраняя
процесс. При назначенной привязке F6 по-прежнему получает терминал.

В QMLTermWidget 8913504f метод Session::done в lib/Session.cpp не испускает
finished при неожиданном CrashExit. KSession::getShellPID в lib/ksession.cpp
читает QProcess::processId через Session::processId. При возобновлении или
следующем нажатии панель проверяет PID. Если процесса уже нет, нажатие
поглощается и штатный sessionEnded выгружает панель. При штатном выходе
действует прежний finished. Немедленное обнаружение аварии в простое не
гарантируется. Постоянного опроса нет.

## Локальная проверка

- `python3 -B qa/keyboard/test_terminal_focus.py` — три теста QJSEngine.
  Подставлены PID и принимающие фокус объекты. Проверены ветви обработчика
  для отсутствующей и назначенной привязки, повтора и завершённой оболочки.
- `bash -n qa/keyboard/terminal-panel.sh` и bash -n вложенных shell и rc,
  `bash scripts/update-translations.sh --check` (3828 сообщений),
  `git diff --cached --check`. qmldom сохранил публичный API TerminalPanel,
  inversions вернул пустой список.

## Интеграция под qa.lock

APP — собранное приложение. OUT — существующий каталог на диске с новыми
именами подкаталогов. MODULE_PARENT содержит QMLTermWidget 2.0 Qt 6.
Потребуются bwrap, g++, pkg-config, Qt6Quick, Qt6Test и Bash.

```bash
bash qa/keyboard/terminal-panel.sh "$APP" "$OUT/pty-exit" exit "$MODULE_PARENT"
bash qa/keyboard/terminal-panel.sh "$APP" "$OUT/pty-unbound" unbound "$MODULE_PARENT"
```

В exit проверяются удаление слова через Ctrl+W, сохранение фокуса при Ctrl+L,
ввод exit, повторный запуск после Alt+Up с новым PID и cwd, EOF через Ctrl+D
и авария только собственного тестового Bash через самосигнал SIGKILL.
После аварии при оставшемся дисплее отправляется Escape. Для каждого сеанса
должны исчезнуть /proc/PID, узел /dev/pts из fd/0 и объект панели, фокус
возвращается к файлам. В unbound проверяются палитра, F6, Escape, F6,
Enter, повторное открытие того же процесса и exit. В probe.log ожидаются
три записи CHECK с released для exit и одна для unbound, затем PASS нужного
маршрута. Прежняя стадия script:keyboard-terminal вызывает только panel.
Эти два дополнительных запуска не проводились локально. Остаются проверка
GUI на интеграционной сборке, системный перехват сочетаний и завершение
окна с работающим дочерним процессом в PTY.
