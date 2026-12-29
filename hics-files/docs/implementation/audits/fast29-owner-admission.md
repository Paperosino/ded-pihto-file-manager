# Проект приёмки REQ-SEC-061 и REQ-KBD-001

Локальная продуктовая ревизия b9b2976d48851bbfc20c5faa9e432171eb86c71c. Интеграционный SHA неизвестен. Обе записи остаются partial. Следующие объекты предназначены для сверки интегратором. Исторические результаты не переносятся. NOT RUN относится к новой ревизии. Поле probes задаёт план, штатный acceptance_contract.probes выбирает только строки PASS. Пустую выдачу для NOT RUN нельзя считать завершённым прогоном.

## Зависимости и запуск

Из hics-files взять точные команды из [проверки прав](fast29-owner.md) и [клавиатуры](fast29-keyboard-product.md). На диске использовать /var/tmp/dpfm/tmp и /var/tmp/dpfm/target-base, CARGO_INCREMENTAL=0, Cargo.lock и локальный offline-кэш. APP и CLI собрать из одного SHA с нативными целями. Для гостя взять конфигурацию из [OWNERSHIP.md](../OWNERSHIP.md), отдельный закрытый HICS_OWNERSHIP_BUILD с tmp, debug, native, доступ к KVM и гостевой образ. Выполнять под штатными ограничениями qa.lock. ci/check-ownership.py берёт блокировку сам. Для клавиатуры нужны штатное окружение Qt, Wayland и пробы из qa/keyboard. Хеши исполняемых файлов, команду, код возврата, журнал и наблюдения сохранить для каждого запуска.

## Пределы доказательств

- gui:STORAGE через scripts/visual/run.py запускает scripts/batch-rename-smoke.py --flow storage. Проверяется частная шина с подменными службами. Решение установленной службы и реальное устройство не проверяются.
- copy-order проверяет CLI через strace. gui:OWNER проверяет сценарий отчёта копирования. Ни один не запускает гостевой --system-copy. Для этого отдельная команда TMPDIR="$HICS_OWNERSHIP_BUILD/tmp" bash scripts/test-ownership-guest.sh --system-copy. Она проверяет DAC и отзыв группы в госте. Для повышенной записи через polkit реализации и пробы в этой ветке нет. Расширять CAP_CHOWN до произвольной записи небезопасно.
- Проверки gui:PROPERTIES, gui:COLUMNS, gui:KEYS и gui:PALETTE покрывают части интерфейса. Они сами по себе не доказывают новые сочетания. Для каждой строки карты нужны начальное состояние, ввод без мыши, наблюдаемый эффект, отмена и возврат фокуса. Отдельная карта и новые пробы поступают от ответственного за QA. Не подменять их общим числом PASS.
- При запуске сравнить фактическую версию QML с tooling/qml-members-v1.json. Сверка --compare-base проверяет изменение описания API. Полная проверка scripts/presentation_contracts.py включает другие этапы и не запускалась здесь.

## Локальные результаты

На изменениях b9b2976d до коммита прошли 8 случаев QJSEngine из fast29-keyboard-product.md, qmldom для двух QML, проверка каталогов переводов и python3 -B scripts/presentation_contracts.py --compare-base dbe3434d6805d3aaab35cf5c7a0774eafb0c19fc. Статический python3 -B qa/keyboard/acceptance.py сообщил 116 PASS и 0 FAIL/GAP. Пройден штатный hook. Предыдущие изолированные результаты указаны в профильных документах. Cargo test, графические прогоны, KVM, полная приёмка и выдача met здесь не выполнялись.

## REQ-SEC-061 · Матрица

```json
{
  "id": "REQ-SEC-061",
  "version": 1,
  "spec": "| REQ-SEC-061 | Операции, требующие прав (монтирование, смена владельца, запись в системные каталоги), MUST идти через `polkit`/`udisks2`. | MUST |",
  "build": "NOT RUN",
  "review": "Ожидается интеграционный SHA и независимая проверка по fast29-owner-admission.md",
  "criteria": [
    {
      "condition": "Смена владельца требует решения polkit для точной операции",
      "route": "OwnershipClient::send → Helper::execute → authorize",
      "expected": "Решение касается запрошенных UID, GID и режима рекурсии",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA.",
      "basis": "",
      "check": "python3 -B ci/check-ownership.py --live --requirements REQ-SEC-061",
      "probes": [
        "script:ownership-kvm-file"
      ]
    },
    {
      "condition": "При отказе отсутствует привилегированный обход",
      "route": "native/ownership/helper.h, Helper::execute",
      "expected": "Отказ политики исключает мутацию",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA.",
      "basis": "",
      "check": "python3 -B ci/check-ownership.py --live --requirements REQ-SEC-061",
      "probes": [
        "script:ownership-kvm-policy"
      ]
    },
    {
      "condition": "Монтирование через UDisks2",
      "route": "storage_fixture.py → smoke_batch_rename.inc, этапы 21 и 22",
      "expected": "NotAuthorized и AccessDenied не меняют точки монтирования и текущую папку. Повтор после разрешения открывает том. Некорректная цель отклонена.",
      "probes": [
        "gui:STORAGE",
        "rust:hics-fm-storage:tests::mount_only_targets_a_single_block_object",
        "rust:hics-fm-storage:tests::mounted_hidden_sibling_blocks_drive_ejection"
      ],
      "check": "--flow storage и тесты hics-fm-storage",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Системный каталог без повышения прав",
      "route": "LocalBackend → /etc/hics-copy-test в госте",
      "expected": "Отказ, групповая запись и отказ после отзыва. Проверены байты, режим, владелец, отсутствие лишних объектов и неизменность контрольного файла.",
      "probes": [
        "copy-order"
      ],
      "check": "Дополнительно --system-copy и cargo test --test copy copy_owner_policy_respects_directory_permissions",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Разделение копирования и смены владельца",
      "route": "CLI → временный fd, интерактивный запрос → polkit",
      "expected": "Копирование не вызывает интерактивного помощника и не открывает соединений. Чужой или непригодный fd отвергнут.",
      "probes": [
        "copy-order",
        "gui:OWNER",
        "script:ownership-kvm-file",
        "script:ownership-kvm-policy"
      ],
      "check": "Дополнительно test-copy-owner-fd.py и test-copy-owner.py",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Повышенная запись в системные каталоги",
      "route": "Запрос записи с недостаточными правами",
      "expected": "Если доступна повышенная операция, точное разрешение polkit предшествует изменению. При отказе нет побочных эффектов.",
      "probes": [],
      "check": "Нет отдельного маршрута и зарегистрированной пробы. Требуется решение по границе ТЗ.",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет отдельного маршрута и зарегистрированной пробы. Требуется решение по границе ТЗ."
    }
  ],
  "criteria_change": "Уточнена граница проверки fd на d7a5c2d7 и f6d451fc."
}
```

## REQ-SEC-061 · Запись реестра

```json
{
  "id": "REQ-SEC-061",
  "source": "docs/spec/20-security.md",
  "line": 157,
  "level": "MUST",
  "status": "partial",
  "implementation_evidence": [
    "native/ownership/helper.cpp",
    "native/ownership/auth.cpp",
    "native/ownership/walk.cpp",
    "crates/hics-fm-qt/cpp/ownership_client.cpp",
    "crates/hics-fm-storage/src/lib.rs",
    "native/ownership/copy_owner.cpp"
  ],
  "verification_evidence": [
    "docs/implementation/audits/criteria/REQ-SEC-061.json",
    "docs/implementation/audits/OWNERSHIP-10a85cf2.md",
    "ci/check-ownership.py",
    "scripts/ownership_acceptance.py",
    "scripts/storage_fixture.py",
    "scripts/test-storage-mount-policy.py",
    "scripts/test-ownership-guest.sh",
    "scripts/ownership-guest/system_copy_verify.py",
    "scripts/test-copy-owner-fd.py",
    "scripts/test-copy-metadata-order.py",
    "docs/implementation/audits/fast29-owner.md"
  ],
  "remaining": "Требуются общая ревизия KVM, storage, CLI и GUI и отдельное доказательство границы повышенной записи. Гостевой DAC не доказывает авторизацию polkit."
}
```

## REQ-KBD-001 · Матрица

```json
{
  "version": 1,
  "id": "REQ-KBD-001",
  "spec": "| REQ-KBD-001 | Ни одна функция MUST NOT быть доступна только мышью. | MUST |",
  "build": "NOT RUN",
  "review": "Ожидается интеграционный SHA и независимая проверка по fast29-owner-admission.md",
  "criteria": [
    {
      "condition": "Ссылка без перетаскивания",
      "route": "Ctrl+L, HTTP и HTTPS, Enter, Tab, Escape либо Space",
      "expected": "Показать origin, не запустить браузер, вернуть фокус",
      "observed": "",
      "probes": [
        "script:address-web"
      ],
      "check": "script:address-web",
      "verdict": "NOT RUN",
      "basis": "",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Отказ для небезопасного ввода",
      "route": "Данные входа либо два URL с CRLF",
      "expected": "Не открывать ссылку и не менять каталог",
      "observed": "",
      "probes": [
        "script:address-reject"
      ],
      "check": "script:address-reject",
      "verdict": "NOT RUN",
      "basis": "",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Выделить ошибку фильтра",
      "route": "Tab из поля фильтра и три варианта активации",
      "expected": "Выделить ровно >10QQ после кириллицы",
      "observed": "",
      "probes": [
        "gui:FILTER"
      ],
      "check": "gui:FILTER",
      "verdict": "NOT RUN",
      "basis": "",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "§13 строки 14 и 15, основные клавиши до запроса буфера",
      "route": "Ctrl+Shift+V, Ctrl+Alt+V и Ctrl+Shift+Insert в файловой панели",
      "expected": "Выбор режима, адрес дочернего каталога, отмена без запуска и возврат фокуса",
      "observed": "",
      "check": "qa/keyboard/extended.sh и keymap.py --extended",
      "probes": [
        "script:keyboard-extended"
      ],
      "reason": "Нет результата на интеграционном SHA.",
      "verdict": "NOT RUN",
      "basis": ""
    },
    {
      "condition": "§13 строка 4",
      "route": "Ctrl+Shift+Enter и Return в split",
      "expected": "Меняется адрес соседней панели, фокус остаётся",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA.",
      "probes": [
        "script:keyboard-extended"
      ],
      "check": "script:keyboard-extended",
      "basis": ""
    },
    {
      "condition": "§13 строка 67",
      "route": "Ctrl+Shift+G с префиксом и без него, Escape, стрелки и Enter",
      "expected": "Контекстное открытие, отмена и группировка по расширению",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA.",
      "probes": [
        "script:keyboard-extended"
      ],
      "check": "script:keyboard-extended",
      "basis": ""
    },
    {
      "condition": "История активной панели",
      "route": "Alt+Down в обычном режиме и Columns",
      "expected": "Одинаковые URI выбираются по индексу. Текущий пункт сохраняет ветвь вперёд. Смена вкладки исключает переход по устаревшему индексу.",
      "probes": [
        "gui:COLUMNS",
        "gui:KEYS",
        "script:keyboard-routes"
      ],
      "check": "Дополнительно history_seek и адресная проба истории",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Меню и команды",
      "route": "Ctrl+M, F10, Ctrl+F1, Ctrl+I, Ctrl+Alt+Space",
      "expected": "Меню, справка, свойства и узел дерева достижимы. Escape возвращает фокус. Ввод текста и Vim сохраняют свои клавиши.",
      "probes": [
        "gui:PALETTE",
        "gui:KEYS",
        "gui:TREE",
        "script:keyboard-extended"
      ],
      "check": "Проверить также команды импорта, экспорта и сброса на временном профиле",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Расчёт размера папки",
      "route": "Ctrl+Alt+S при одной выбранной папке",
      "expected": "Правильные размер и число объектов. Отмена до завершения inspect не запускает повторный расчёт.",
      "probes": [
        "gui:PROPERTIES",
        "gui:PARTIAL_USAGE"
      ],
      "check": "Нужна адресная проба строки 117 по fast29-keyboard-product.md",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    },
    {
      "condition": "Полное покрытие требования",
      "route": "Все действия мыши, контекстные меню, вкладки, панели, столбцы и диалоги",
      "expected": "Для каждого действия доказан клавиатурный эквивалент и возврат фокуса. У каждого исключения есть проверяемое объяснение.",
      "probes": [
        "script:keyboard",
        "script:keyboard-routes",
        "script:keyboard-extended",
        "script:keyboard-live",
        "gui:KEYS",
        "gui:PALETTE",
        "gui:FOCUS",
        "gui:MODALFOCUS"
      ],
      "check": "Сверить с независимой картой QA и tests/keyboard/EXCEPTIONS.md",
      "observed": "",
      "basis": "",
      "verdict": "NOT RUN",
      "reason": "Нет результата на интеграционном SHA."
    }
  ]
}
```

## REQ-KBD-001 · Запись реестра

```json
{
  "id": "REQ-KBD-001",
  "source": "docs/spec/14-keyboard.md",
  "line": 77,
  "level": "MUST",
  "status": "partial",
  "implementation_evidence": [
    "qml/Hics/Files/FilterBar.qml",
    "qml/Hics/Files/HicsFileManager.qml",
    "qml/Hics/Files/PropertiesDialog.qml",
    "qml/Hics/Files/FileView.qml"
  ],
  "verification_evidence": [
    "docs/implementation/audits/criteria/REQ-KBD-001.json",
    "docs/implementation/audits/keyboard-693cd117.md",
    "docs/implementation/KEYBOARD_ERROR_AND_WEB.md",
    "qa/address-web/run.sh",
    "qa/address-web/probe.cpp",
    "qa/address-web/reject.sh",
    "qa/address-web/rejected.cpp",
    "crates/hics-fm-qt/cpp/application.cpp",
    "docs/implementation/KEYBOARD_VIEW_ACCEPTANCE.md",
    "qa/keyboard/navigation-keys.cpp",
    "qa/keyboard/split.cpp",
    "qa/keyboard/grouping.cpp",
    "qa/keyboard/equivalence.py",
    "qa/keyboard/all.sh",
    "qa/keyboard/extended.sh",
    "qa/keyboard/live-gate.sh",
    "tests/keyboard/EXCEPTIONS.md",
    "docs/implementation/audits/fast29-keyboard-product.md"
  ],
  "remaining": "Нужны интеграционные пробы истории, меню, расчёта папки и полная карта эквивалентов с фактическим результатом и возвратом фокуса."
}
```
