# SEC-020, VFS-032, граница P. Атрибуты симлинков

База b6d776dd. Нормативное исключение META-060 сохранено. Для удерживаемого
O_PATH | O_NOFOLLOW симлинка проверяем procfs, открываем self/fd через openat2
относительно входа в procfs, проверяем числовой компонент и его соответствие
dev/ino симлинка. List, get и set используют *xattrat относительно полученного
дескриптора. Ввод пользователя не используется для повтора. Отказы, включая
ENOSYS, возвращаются вызывающему. Обычные файлы и каталоги не допускаются.
Путь в тестовом коде служит независимой сверке inode.

Предполагается общая таблица дескрипторов процесса. Проверка dev/ino не является
атомарной защитой от подмены fd в чужой таблице при CLONE_FILES unshare.
Не переносить на такой режим без пересмотра привязки. Открытие каталога
потока для остальных операций сохранилось. Не считать эту проверку решением
вопроса о resolve=0 при повторном открытии обычного файла на старом ядре.

На 7.3.8-1-cachyos сборка из отдельного target с выключенным incremental,
двумя задачами Cargo, ограничениями 4 ГиБ и MemorySwapMax=0. Тестовый
бинарник 1999e9640bac88da8a9899f27d49986005d699bd2a902080465aa9ba1a5c0e56.
Шесть тестов прошли два раза, включая удаление и замену симлинка, отсутствие
цели и запрет записи через ссылку в цель. Строгий Clippy прошёл для lib и tests.
SHA-256 полной трассы cbc4f2b48af0fa145e1d3db8c82d57c9ec594c480a73da3e9601bda740662b3d.
Проверены результаты вызовов и девять отрицательных изменений трассы.

Из hics-files, BIN — тестовый бинарник backend-local на проверяемом срезе.

```bash
cargo test --locked --offline -p hics-fm-backend-local --lib --no-run --message-format=json
cargo clippy --locked --offline -p hics-fm-backend-local --lib --tests -- -D warnings
strace -f -qq -yy -o "$OUT/full.trace" -e trace=close,openat2,listxattr,getxattr,setxattr,lgetxattr,lsetxattr,llistxattr,listxattrat,getxattrat,setxattrat "$BIN" sys::xattr_fd::tests --test-threads=1
python3 -B crates/hics-fm-backend-local/tests/xattr_trace.py "$OUT/full.trace"
```

Эта команда заменяет прежнюю диагностическую проверку P на абсолютное имя.
Нужны повтор в интегрированной ревизии и проверка минимального ядра.
