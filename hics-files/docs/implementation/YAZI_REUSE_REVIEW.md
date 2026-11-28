# Переиспользование Yazi для Rust + QML

28.11.2026. Исследован исходный код Yazi на commit
`af6850648e34bb9276d08965e1886fe8497c0734` (23.11.2026), checkout
`/tmp/hics-yazi-review`. Это source review двумя независимыми агентами и
оркестратором; Yazi не собирался, не встраивался, выигрыш не измерен.
Существующее ядро не заменено. Решение о миграции этим документом не принято.

## Вывод

Переиспользовать Yazi технически возможно и разумно исследовать прежде, чем
разрабатывать очередной аналогичный механизм самостоятельно. Подходящие кандидаты:
VFS/remote backends, watcher, scheduler/task model, файловые обходы и fast-path
копирования. Но весь `yazi-core` не является готовой независимой GUI-библиотекой,
а неизменённые операции не реализуют строгий safety/durability контракт нашего ТЗ.

Практический кандидат — закреплённый upstream/fork и адаптер под существующий
VFS/Qt-мост. Наши QML, оформление HICS, модели/выбор, desktop integration и
проверенные journal/recovery механизмы могут сохраняться. Насколько выгодно
извлекать каждый модуль вместо его прямого подключения, должен показать прототип.
Объём уже написанного собственного кода не является аргументом против замены;
сравнивать нужно конечную корректность и стоимость сопровождения.

## Факты по исходникам

Все ссылки ниже закреплены на исследованном commit.

- [Лицензия MIT](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/LICENSE)
  допускает повторное использование с сохранением copyright/license notice.
  Иконки и зависимости требуют отдельного учёта своих лицензий.
- [Workspace](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/Cargo.toml)
  требует Rust 1.99.0; наш toolchain закреплён на 1.85.0. Нельзя просто снизить
  rust-version в чужом manifest и считать совместимость доказанной.
- [Core](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-core/src/core.rs#L1-L49)
  содержит терминал Raterm, Ratatui geometry, input/confirm/help и файловый manager
  вместе; `Core::make` принимает terminal. Это не независимый filesystem engine.
- [Headless](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-headless/src/headless.rs)
  инициализирует FS/VFS/runner/config/DDS/plugins и удерживает receivers.
  Это полезная точка входа, но не готовый CRUD/model/events API для QML.
- [VFS API](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-vfs/src/engine/engine.rs)
  имеет настоящие async функции copy/stat/read_dir/capabilities и backend dispatch.
  [Зависимости](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-vfs/Cargo.toml)
  включают Lua, config, runner, widgets и SFTP. Это не маленькая изолированная crate.
- [Scheduler](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-scheduler/src/scheduler.rs)
  имеет copy/move/delete/trash/task handles и priorities; события/прокси и
  process tasks связаны с окружением Yazi. Нужна адаптация к GUI.
- [README VFS](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-vfs/README.md)
  и [scheduler](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-scheduler/README.md)
  прямо предупреждают об отсутствии гарантий стабильности внешнего API.

## Проверенные разрывы с нашим ТЗ

Это различие контрактов, а не утверждение о бесполезности Yazi.

| Требование | Проверенный путь Yazi | Что необходимо при адаптации |
|---|---|---|
| OPS-001/002: temp + атомарное появление | [Local copier](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-fs/src/copier/linux.rs#L180-L201) открывает `self.to` и делает set_len(0) | Направлять запись в staging FD/path, проверять и атомарно публиковать; простой GUI этого не меняет |
| OPS-041: проверка перед удалением cross-FS источника | [move_do](https://github.com/sxyazi/yazi/blob/af6850648e34bb9276d08965e1886fe8497c0734/yazi-scheduler/src/file/file.rs#L184-L200) после copy удаляет source pathname; ошибка удаления игнорируется | Сохранить/добавить проверку содержимого, identity, точные partial/unknown outcomes и безопасную source retirement |
| Journal/Undo/recovery | В просмотренных scheduler/fs/vfs нет доказанного persistent undo/crash-resume контракта | Сохранить или перенести наши механизмы; отдельно проверить весь нормативный сценарий |
| QML/HICS | Терминальные виды и глобальные события/конфигурация | Собственная проекция Qt, мышь/клавиатура, portals/clipboard/DnD, visual/motion contract |

И у Yazi есть реальные защиты: local copier сравнивает dev+ino открытых src/dst
до truncate, имеются cooperative cancellation, byte progress, symlink handling,
unique-name/force policies и remote transfer. Их нельзя объявлять отсутствующими
из-за несовпадения с нашим более строгим контрактом.

## Проверяемый следующий шаг

Отдельный прототип адаптера, без удаления текущего backend:

1. Закрепить исходники, toolchain и зависимости, собрать минимальную выбранную
   FS/VFS часть без запуска терминального интерфейса и изменения системного Rust.
2. Передать listing/stat/watch в настоящий QML model; проверить stable identity,
   raw/non-UTF-8 имена, cancellation и выход с активными задачами.
3. Выполнить local copy и remote read/copy с нашими progress/errors; определить,
   можно ли использовать наш staging/journal поверх нужного низкоуровневого API.
4. Проверить occupied target, symlink/source/parent replacement, ENOSPC,
   interruption/process crash и cross-FS source lifetime. Успех happy path не
   разрешает удалять собственные safety механизмы.
5. По доказанным результатам выбрать прямую зависимость, maintained fork,
   извлечение отдельных модулей или отказ для конкретного участка. Не обещать
   сроки/процент ускорения разработки до этого сравнения.
