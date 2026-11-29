# Rename workflow — 2026-11-30

Статус: этот срез принят по перечисленным ниже проверкам.
Этот отчёт не повышает требования до `met`.
Нормативный источник — `docs/spec/13-interaction.md`, §9.1.

## Контракт реализации

- Tab в поле имени подтверждает rename и начинает редактирование следующего
  элемента; Shift+Tab — предыдущего. Сосед фиксируется до операции в видимом
  порядке, до пересортировки. Обход не зацикливается: на границе завершается
  обычное переименование. Остальные контролы сохраняют стандартный обход формы.
- Ошибка сохраняет тот же draft/URI/editor. То же имя не создаёт файловую
  операцию; переход к соседу остаётся допустимым.
- Continuation принадлежит исходной панели, location, режиму, generation и
  сохранённому source receipt. Она ожидает авторитетный `renameCommitted`,
  затем публикацию проекции; один `creatingDirectory=false` ещё не завершение.
- При переименовании раскрытого Tree-каталога URI сохранённого дочернего соседа
  меняется только по подтверждённому source/target prefix. Его identity остаётся
  прежней; новое наблюдение пути не выдаёт новых полномочий на операцию.
- Повторные Enter/Tab блокируются и во время worker, и в промежутке до завершения
  continuation. Escape в последнем промежутке прекращает продолжение, но не
  изображает уже совершённую операцию отменённой.
- F2 передаёт фокус постоянному редактору синхронно после проверки admission.
  Первый следующий символ не должен теряться до Timer(0). Проверки владельца,
  source URI, location, режима и generation сохранены.

## Публикация результата

`PendingCreated` больше не является разрешением выбрать любое совпадение имени.
Имя используется только как locator. Нужны точный target URI, равенство всей
frozen LocalIdentity, правильный владелец selection context и поколение refresh.
Rename мигрирует существующее выделение, а не получает полномочия mkdir.
Mkdir может автоматически выбрать результат только при неизменной ревизии
пользовательского выбора. Более новый выбор или навигация имеют приоритет.

Отсутствующие birth/mount поля допускаются только при точном равенстве frozen
receipt; это сохраняет ограничения провайдера, а не исключает inode reuse.
Дополнительного файлового I/O в GUI thread не добавлено. Независимый read-only
review не обнаружил дефектов в этом срезе; это не замена runtime/race проверкам.

## Доказательства и исправления самих проб

`scripts/rename-workflow-smoke.py` использует private HOME/XDG/runtime на диске,
контролируемые Qt pointer/key events, кадры, frozen receipts и независимый
no-follow инвентарь namespace/payload/inode и журнала. Это не физический ввод
композитора, не проверка native IME и не естественное воспроизведение race.

Подтверждённый RED быстрого ввода: свежий executable до исправления принял F2,
но immediate Ctrl+A/text не попали в поле; stage5 увидел исходное имя вместо
`z-renamed.txt`. Лог `/var/tmp/dpfm/rename-workflow-rapid-red-fresh.log`.
После исправления все пять видов прошли этот сценарий:
`/var/tmp/dpfm/rename-workflow-rapid-green.log`.

Обнаружена ошибка оркестратора: сборка только `-p hics-fm-qt` не перелинковывает
`hics-fm-app`. Недействительные текущие evidence группы `gallery-actions-current`,
`gallery-actions-narrow`, `rename-workflow-rapid-red` явно помечены файлом
`INVALID_CURRENT_SOURCE_EVIDENCE.txt`. Последующие сборки используют пакет
приложения; новый маркер проверен в самом executable. Правило закреплено в AGENTS.

Два исправления probe, не продукта:

- Gallery last-boundary нажимал центр карточки — кнопку Retry thumbnail.
  Это доказано actual failure PNG и scene frame получателя. Выбор теперь
  выполняется по настоящей подписи того же live delegate; exact URI/current/
  identity assertions не ослаблены. Логи и PNG находятся в группе
  `/var/tmp/dpfm/rename-workflow-gallery-boundary-diagnostic/`.
- Negative control программной смены фокуса проходил assertions, но cleanup
  отправлял Escape фильтру. Теперь после сохранения неизменного evidence проба
  реальным кликом возвращается в прежний editor, проверяет draft/receipt и
  завершает его Escape. Это отдельный этап после доказанного результата.

## Проверки и границы

GUI workflow: проверены 96 сценариев (75 = 15 вариантов × 5 видов,
Tree parent→child отдельно, 20 ru/narrow/reduced). Четыре прошедших случая
last-boundary находятся в группе с общим failed из-за Gallery setup; исправленный
Gallery last-boundary проверен отдельно. Ошибка группы не скрывается. Общий
workspace suite дал 771 libtest PASS, ignored=0; наблюдалось 5 SKIPPED сообщений
(включая self-test helper, точное число условных пропусков неизвестно). Строгий
Clippy workspace/all-targets/all-features offline/locked прошёл после удаления
expect/unwrap из нового кода и тестов, без lint allowances. 21 regression case
предыдущей волны прошли (en9, ru/narrow/reduced9, focus-supersession3).
Статические translations/motion/contrast/symbol gates, Qt6 parse, Python7+9+10
прошли. После lint-правки suite повторно прошёл: 771 тест за 8.2 s
(предварительная сборка учитывается отдельно). Итоговый app build и ещё 7 GUI
сценариев прошли: next-chain во всех пяти видах, Gallery rapid-input, Tree
parent→child. Это дополнительные проверки, а не новые уникальные варианты. Focus-loss commit,
slow second click, basename preference, полная filter/remote/native IME/AT,
high-contrast и крупный текст остаются открыты. Эти требования не объявляются
выполненными на основании нынешнего среза. Замечание пользователя о смещении
действий Gallery пока не воспроизведено; произвольный optical offset не добавлен.

## Evidence archive

Итоговые логи/JSON/JSONL сохраняются в
`/var/tmp/dpfm/evidence-rename-workflow-20261130/` с SHA256 manifest и acceptance.json.
Просмотренные PNG и принадлежащие этой волне fixture/worktree удаляются после
приёмки; предыдущие path PNG в этом отчёте описывают момент диагностики,
а не обещают постоянное хранение кадров. Общий shared target сохраняется.
