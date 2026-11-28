# Изолированный headless-прототип Yazi

**НЕ ПРИНЯТ: Cargo-сборка и functional fixture ещё не запускались.**
Это сохранённый исследовательский артефакт передачи, не рабочий backend.
Последнее направление пользователя — COSMIC как источник идей/подходящих
механизмов без переноса готового приложения или операций целиком. Этот
эксперимент не является выбранной архитектурой и не требует продолжения.


Это отдельный Cargo workspace; production crates/QML не подключаются и не
заменяются. Upstream MIT: <https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/LICENSE>.
Все четыре прямые Yazi-зависимости закреплены на этом commit. Нужен Rust >=1.99,
а не production toolchain 1.85. Компиляция требует сетевого доступа к git/crates
и нативных зависимостей upstream (включая сборку Lua); используйте отдельный
уже установленный toolchain, не меняя системный default.

```sh
cargo +1.99.0 build --manifest-path experiments/yazi-backend/Cargo.toml
python3 experiments/yazi-backend/check-fixture.py
```

Проверка создаёт собственный временный каталог 0700 и удаляет только его. Можно
передать путь к уже собранному бинарнику первым аргументом check-fixture.py.

CLI: `list ABS_DIRECTORY`, `stat ABS_PATH`, `copy ABS_SOURCE ABS_STAGING_FILE`.
Аргументы ОС сохраняют POSIX байты; stdout — NDJSON. `entry.name_bytes` и
`started.destination_bytes` — массивы байтов, не lossy UTF-8. События: entry,
stat, started, progress, done, cancelled, error. `error` завершает процесс с 1.
list имеет предел 10000 записей; при превышении результат частичный с error.
Статистика берётся из Yazi VFS lstat, а не follow-symlink stat. Это не модель
стабильных идентификаторов и не QML integration. Счётчик copy bytes суммирует
инкременты Transit; progress выдаётся не чаще 10 раз/с, stdout backpressure
приостанавливает адаптер. CLI обслуживает один запрос на процесс.

Copy разрешает только local regular source и новый explicit staging pathname.
Родитель должен быть canonical, принадлежать текущему uid и иметь mode 0700;
create_new исключает случайное усечение существующей цели. Запись делает
upstream `yazi_vfs::copy`, собственного copier нет. Граница: приватным staging
не должен параллельно управлять другой процесс того же uid. Проверка pathname
не является защитой от hostile same-uid parent replacement. Это НЕ production
публикация: нет atomic rename, fsync, journal, undo, source identity validation
или удаления источника. Partial staging оставляется для осмотра владельцу.

Любой байт stdin запрашивает отмену; EOF ничего не отменяет. Адаптер drop-ает
Transit (кооперативная отмена upstream при следующей проверке). `cancelled`
означает запрос отмены, не доказанную остановку фонового syscall. Tokio runtime
при выходе ждёт blocking worker; верхней гарантии времени отмены upstream нет.
Fixture детерминированно проверяет отмену на старте, не воспроизведение отмены
посреди I/O. Runtime completion и cancellation на больших реальных дисках
требуют отдельной проверки. Ошибка/отмена может оставлять пустой/частичный файл.

`yazi_headless::init_common()` вызывается один раз внутри Tokio runtime и
receivers удерживаются до завершения запроса. Он инициализирует process-global
shim, shared events, FS, VFS, runner. Полный `init()` не вызывается: терминал,
boot defaults, загрузка user config, DDS и plugin setup не нужны local paths.
Remote/Lua engines этим прототипом не разрешены/не проверены. Это процессный
адаптер, а не безопасная многократная инициализация внутри QML-процесса.
