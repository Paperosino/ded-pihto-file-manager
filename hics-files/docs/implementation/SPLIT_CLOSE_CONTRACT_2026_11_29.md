# Закрытие split: подтверждённый дефект и контракт следующего среза

Read-only аудит текущего `c7c3ac2`, не реализация и не VIS-070 PASS.

Норма VIS-070: сохраняется намеренно выбранная панель; меню поясняет, какую половину
закрывают; владение job не зависит от исчезновения панели. VIS-069 также запрещает
доставку keyboard commands скрытой половине. VIEW-061 требует независимую историю.

Сейчас `toggleSplit()` всегда выключает secondaryActive, а
`secondaryLoader.active: splitOpen` уничтожает вторую FileView с проекцией. Navigate
primary в её каталог не является исправлением: Columns history, filter draft,
cursor/scroll, selection, tree state и child FolderModel/job ownership не переезжают
вместе с URI. Сохранение одного secondaryFolder также недостаточно.

Минимальная архитектура: две стабильные pane identity; secondary создаётся лениво
один раз; split управляет размещением, а не временем жизни панели. В single режиме
видима выбранная панель с тем же QObject-графом, противоположная скрыта. При reopen
возвращается прежняя пара без openDirectory и сброса навигации. Максимум две панели,
без произвольного реестра «осиротевших» задач. Это настоящая сохранённая панель,
а не удержание старой модели ради crossfade-декорации.

Необходимые одновременные изменения: activeFileView независимо от splitOpen;
layout/visible/enabled/accessibility скрытой половины; инициализация secondary
только впервые; inactive watch category для скрытой панели; сохранение Connections
ошибок/завершения jobs; guards от перехвата нового focus owner; понятное действие
«оставить текущую панель» с фактическим каталогом. Просмотреть все primary-specific
consumers HicsFileManager, включая sort, activation, filter, status, address, watch.

Oracle: равенство FileView и activeDirectoryModel QObject до/после для обеих сторон;
настоящие Back/Forward, retained filter draft, mode, cursor, видимое selection/scroll,
Columns chain; job завершается после закрытия split; повторное открытие сохраняет
обе истории. Hidden pane не принимает mouse/keyboard и не объявляется AT как видимая.
Нужны кадры normal/narrow, ru/en и соответствие M3 Expressive для изменённой команды.

Отдельный долг: Columns eviction/смена проекции может уничтожить ownerModel независимо
от split. Один retention панели не доказывает произвольное lifetime задач. Нужны
отдельная проверка и дальнейшее отделение операции от presentation lifetime.
