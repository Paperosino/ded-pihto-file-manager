# Trash: потеря captured identity, read-only аудит

Подтверждено чтением пути `FolderModel::trash_selection` → `trash::trash`.
На момент исходного аудита runtime red/green и исправления ещё не было;
последующий срез и свидетельства описаны отдельно ниже.

## Последующий срез: реализация и текущие свидетельства

Checked backend и подключение модели интегрированы после аудита. Модель сохраняет
listed LocalIdentity; missing identity отклоняет всю admission без запуска worker.
`trash_checked` сравнивает no-follow observation до мутаций корзины, держит source
inode/parent pinned, повторяет проверку перед no-clobber rename. Неопределённость
post-rename наблюдения возвращает Published с сохранением trashinfo.

Красный GUI-прогон `/var/tmp/dpfm/trash-identity-gui-red/result.json` на старом backend
с новой пробой действительно перенёс replacement в private Trash; original остался
в bundle.saved с исходным содержимым. Красный независимый backend-тест с адаптером
старого `trash`, игнорирующим expected, падает на «moved the replacement inode»
(`/var/tmp/dpfm/trash-identity-backend-red.log`). Адаптер использовался только в
отдельном red worktree и не интегрирован в продукт; после проверки сохранён как
`/var/tmp/dpfm/trash-identity-red-adapter.patch`, временное дерево удалено.

Независимый backend green `/var/tmp/dpfm/trash-identity-backend-green.log` проходит:
replacement/vanished/symlink-no-follow и положительные контроли в private subprocess,
без ignored tests и изменения глобального окружения процесса набора.
GUI green `/var/tmp/dpfm/trash-identity-gui-green/result.json` и
`trash-identity-gui-green-ru/result.json` проходят для обеих панелей (второй прогон:
ru+narrow+reduced): оригинал под сохранённым именем и replacement остаются со своими
байтами/identity; trash entry не публикуется. Положительный normal Delete проходит
в `trash-identity-positive-final/result.json`. Полный suite/Clippy ещё выполняются.

Отдельная проверка интеграции обнаружила ложный текст legacy Published mapper:
«source was kept» нельзя применять к uncertain post-rename. Checked-only mapper
теперь сообщает возможное перемещение и необходимость проверки обоих расположений,
не гарантирует сохранение исходника; добавлены en/ru переводы и regression test.
Legacy сообщение для retained copy сохранено. После этого дополнения финальная
GUI-проба `/var/tmp/dpfm/trash-identity-final-verified/result.json` прошла для обеих
панелей, ru+narrow+reduced; просмотрен русский error banner на узком кадре.
Полный suite после корректировки структурного no-clobber gate: 755 libtest PASS,
ignored=0, аудит PASS (`trash-identity-final-suite2.log`). Старый lexical gate
проверял только делегирующий trash wrapper; теперь проверяется общий trash_impl,
с прежним запретом plain rename и negative control. Форматирование Rust PASS.
Строгий Clippy workspace/all-targets/all-features `-D warnings` PASS
(`/var/tmp/dpfm/trash-identity-final-clippy.log`).

Ограничения остаются: check→rename и check→unlink не атомарны по inode.
Checked EXDEV временно Unsupported с сохранением источника и rollback собственной
служебной записи: существующий recursive pathname-copy fallback не связывает корень
с captured inode. Unchecked API сохраняет старый partial/source-retained fallback.
Это открытый долг полной checked cross-filesystem операции, а не полная готовность
корзины. Tree обычный Delete этим срезом не добавлен.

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
