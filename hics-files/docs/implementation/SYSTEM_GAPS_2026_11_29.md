# Следующие системные исправления (2026-11-29)

Это журнал подтверждённых проблем, не исключения из полной спецификации.

Обновление: schema/unknown-field writer исправлен и проверен через
view-integrity-final2/result.json. Ниже сохранён исторический repro. UI уведомления,
полная backup/migration/repair политика остаются открытыми. Общий pane-owned Rust
selection owner подключён; текущие доказательства и незакрытые границы приведены
в SHARED_SELECTION_2026_11_29.md. Ниже сохранён исходный диагноз до этого среза.

## Исправленный путь: недопустимая схема views.json разрешала перезапись

Root воспроизвёл в private fixture: источник `{"global":[],"views":[]}` принят
инициализацией; реальный header drag и normal quit заменили его документом дефолтов
с новой шириной. Приложение завершилось0. Evidence:
`/var/tmp/dpfm/view-schema-loss/result.json`, `app.log`,
`/var/tmp/dpfm/probe-view-schema-loss.py`. Это **REPRODUCED BUG**, не PASS продукта.
SHA943f4a0a832ad6093bda59eb8cdb73245b830b66f9d0be9ee233bf5958c986b8.

Read-only source review: `view_store::read_store_at` проверяет только object root;
`import_document` пропускает неверные типы global/views/records. Следующий writer
считает инициализацию успешной. Отдельные примеры для regression: смешанный документ
с корректной записью и неверным типом другой; неизвестная версия999; неизвестные
ключи root/global/per-folder; вложенный объект с полем zoom перед top-level zoom.

Парсер `field()` ищет первое текстовое имя без учёта уровня: вложенное unknown поле
может подменить известное. Импорт уже использует serde_json::Value; надо типизированно
читать непосредственные поля и сохранять unknown данные при изменении известных,
проверяя CFG001/002/005. Неверная схема/несовместимая версия не разрешает молча
публиковать дефолты. Повреждённые байты сохраняются; UI repair и миграции требуют
отдельно подтверждённого контракта. Уже ограниченное take(limit+1) чтение и atomic
NamedTempFile сохраняются. Не надо заново чинить старый metadata/read race.

## Полное выделение требует общего Rust owner

Нормативные опоры: spec13:267–268 — Rust selection source of truth;
375–378 — полный набор при sort/filter и view change, hidden retained items и visible
counter; SEL028/031 без исключений; spec12:233 — selection принадлежит вкладке;
spec11:259–263 — SelectionController и IsSelected. Текущие QML Tree URIs и отдельные
FolderModel selections являются несколькими владельцами.

Направление: общий Rust owner на навигационный контекст вкладки/панели с URI,
наблюдённой identity, anchor/lead независимо от Loader и каталожных моделей.
Проекции вычисляют видимое подмножество и display order; отсутствие в проекции
не означает подтверждённое исчезновение файла. SelectAll/Invert ограничены видимым
порядком. Не повышать готовность по scaffold без подключённого пользовательского пути.

Нельзя молча сделать retained selection новым набором destructive targets.
Operation snapshot остаётся отдельным immutable URI+identity payload в момент
команды/открытия диалога, по COPY_SOURCE_SNAPSHOT.md. Нельзя тихо выполнять лишь
подмножество и сообщать успех всего выбора. Политика off-projection операций и
видимый пользователю состав должны быть явно согласованы с документацией; spec
не требует автоматически открывать synthetic collection при смене вида.

Затронуты: FileView selectionCount/statusTotal/selectionSourcesJson и Copy/Cut;
HicsFileManager permanent delete/Move ещё использующие folder.selectedCount;
Properties cursor semantics; Tree selection; drag URI payload; per-folder history.
VFS spec06:1902–1917 уже допускает плоские entries с собственным URI; это техническая
возможность, не UX-разрешение скрыть смену навигационного контекста.

Пробы обязательны: nested Tree→flat, mixed parents, filter hidden retain/visible
counter, inode replacement, новый выбор до callback, быстрые смены вида и навигация.
Частные handoff fixes не закрывают этот архитектурный scope.
