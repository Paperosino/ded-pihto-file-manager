# Trash: потеря captured identity, read-only аудит

Подтверждено чтением пути `FolderModel::trash_selection` → `trash::trash`.
Runtime red/green и исправление пока не выполнены.

`model.rs::trash_selection` получает видимые выбранные записи, но сохраняет только
PathBuf. `entry.local_identity` не передаётся worker. Backend `trash(original)`
проверяет текущий объект по пути, выбирает безопасную корзину и делает no-clobber
rename через pinned parent. Эти гарантии не связывают объект с ранее выбранным inode.
Замена имени до старта worker может отправить replacement в корзину вместо исходного
выбранного объекта. No-clobber назначения и O_NOFOLLOW не исправляют эту потерю.

Минимальный следующий срез: сохранить Source с captured LocalIdentity из модели;
добавить checked-вход существующего backend, fail-closed при отсутствующей identity;
сравнить no-follow observation до .trashinfo и у pinned parent перед rename.
Не переписывать корзину. Сверить существующие LocalIdentity::matches_observation,
namespace/sys::stat_at и NoReplaceChecked в rename.rs. Последняя проверка перед
renameat2 не делает syscall условным по inode: остаточная check→rename гонка должна
оставаться явно описанной, включая uncertain/post-observation контракт.

Детерминированный oracle: captured source → контролируемый barrier → rename original
в saved → replacement под старым именем → worker. Старый путь удаляет replacement;
исправленный должен оставить оба объекта, вернуть SourceChanged, не публиковать
trash entry и убрать только собственную служебную запись. Нужны положительный
контроль, symlink/no-follow и missing-identity. Это контролируемая подмена, а не
естественное воспроизведение редкого бага.

REQ-OPS-060 задаёт Delete→Trash, REQ-OPS-061 — trash-spec. REQ-SEL-987 близок по
намерению (исчезновение объекта не должно направлять действие на соседа), но буквально
не описывает замену inode под тем же именем. Отдельный numbered REQ о frozen identity
для trash в проверенных разделах не найден: не приписывать эту гарантию чужому ID.
Captured identity уже является инженерным контрактом других destructive snapshots.

Tree plain Delete сейчас перехвачен FolderTree.handleKey с сообщением об отсутствии
nested operations; контекстное меню имеет Move и permanent-delete, а не Trash.
Поэтому flat Trash и проверка его lifetime не доказывают поддержку Tree Trash.
