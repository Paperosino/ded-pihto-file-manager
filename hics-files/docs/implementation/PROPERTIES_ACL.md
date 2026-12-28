# ACL в свойствах

Срез REQ-META-118 (spec 08 §13.3). `Permissions` показывает `rw-r--r--+ (0644)`,
когда у файла есть расширенный access ACL; строка «Access control list» перечисляет
его entries в том же виде, что `getfacl`:

```
user::rw-
user:nobody:r--
group::r--
mask::r--
other::r--
```

## Что считается «расширенным»

`+` — это `acl_grants_beyond_mode`: три базовых entry (`user_obj`, `group_obj`,
`other`) повторяют mode и `+` не получают; любой named user, named group, mask или
default entry — получают. Это совпадает с `ls -l`, а не с «есть ли атрибут»:
файл с ACL из трёх базовых entries неотличим от файла без ACL.

Групповой класс показывается уже пересечённым с mask (`acl_masked`) — ядро
применяет mask до того, как named entry или group entry что-либо разрешает.
Игнорировать mask значило бы показать доступ, которого нет.

## Как читается

`backend-local/src/sys/acl_wire.rs`: `fgetxattr("system.posix_acl_access")` через
уже открытый дескриптор (`O_RDONLY|O_NOFOLLOW`, `O_PATH` даёт `EBADF`), потолок
4+8192 байт и 1024 entry, little-endian разбор. `backend-local/src/acl.rs` строит
`AclSnapshot`; `metadata.rs` открывает родителя и entry по одной паре
(дескриптор + имя), поэтому rename во время чтения не даёт ответ про другой файл.

Три ответа различаются намеренно:

| Ответ | Значение |
|---|---|
| `Some(acl)` | атрибут прочитан, `acl.extended` говорит про `+` |
| `Some(snapshot(&[]))` | атрибута нет (`ENODATA`) — сверх mode ничего |
| `None` | `EOPNOTSUPP`: ФС не хранит ACL вообще, это не «ACL нет» |

Симлинк (`ELOOP` при `O_NOFOLLOW`) и отказ в чтении не превращаются в «ACL нет»:
показывается собственный mode ссылки. Symlink — байты, не UTF-8: имя в ACL
`user:nobody:` резолвится через ту же NSS-функцию, что и владелец, число
показывается, если имени нет.

## Проверки

| Проба | Что доказывает |
|---|---|
| `HICS_FM_SMOKE_PROPERTIES=1` | файл без ACL: `perms=rw-r--r-- (0644)`, `acl=` пуст, `links=1` |
| `HICS_FM_SMOKE_ACL=1` (+ PROPERTIES) | gui-smoke.py ставит `setfacl -m u:nobody:r` и сверяет `getfacl`; приложение печатает `rw-r--r--+`, пять entries и `user:nobody:r--` |

Unit: `core meta::acl_tests` (6), `sys::acl_wire::tests` (4), `acl::tests` (4 +
реальный `setfacl` round-trip).

Любая из них падает, если `+` станет девятым символом, если базовые entries
начнут считаться расширенными, или если имя entry перестанет резолвиться.

## Решения по ходу

- Панель свойств резолвит имена uid/gid в async-задаче, а не на UI-потоке:
  sssd/LDAP могут отвечать секундами, а панель блокирует интерфейс.
- На FB `tmpfs` (или `/dev/shm`) `nlink` каталога равен 1, и
  `properties::count_wiring_tests::a_directory_reports_a_count_from_its_link_count`
  падает, потому что ожидает btrfs-значение 4. Продукт это обрабатывает
  (`from_nlink(1) → None`), тест завязан на ФС; на btrfs в `TMPDIR` он зелёный.
## 28 декабря · Escape во время применения прав

В 4623ab6a отклонение AclEditorDialog через Escape вызывает cancelSave,
если запись идёт и остановка ещё не запрошена. Ранее закрытие редактора
могло только скрыть прогресс. Для REQ-UX-003 сценарий acl-escape в
[пробе прав](../../qa/permissions-progress/run.sh) проверяет закрытие,
индикацию остановки в свойствах и результат на диске. Фикстура задерживает
ответ уже выполненной записи. После освобождения барьера ожидается 0700,
даже если пользователь успел отменить ожидание.

При панике после запроса остановки guarded_save переводит ошибку в
OperationError::Worker. Для REQ-ARC-024 предусмотрен тест
save_panic_after_stop_is_delivered_as_worker_failure. Проверка Rust не
подтверждает геометрию, клавиатурный маршрут и возврат фокуса. Для них
нужен запуск на собранном GUI и просмотр кадров. Прогон кандидата ожидается.
