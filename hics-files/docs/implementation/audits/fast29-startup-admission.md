# Fast29. Допуск запуска и клавиатуры

29.12.2026 МСК. База 3f7640ae, код запуска 734224ec, 7c0d1759, acede379, маршруты da266638, 2c761e44. Этот документ сопровождает новые пробы. Интеграционный SHA и квитанции отсутствуют. Все четыре требования остаются partial. Изменять реестр и подтверждать met может интегратор после фактической проверки.

| ID | Привязка | Что ещё необходимо доказать |
|---|---|---|
| REQ-PERF-176 | 01-competitive-analysis.md:1148 | Первый swap от запуска и отклик в пределах 400 мс, параллельное чтение профиля |
| REQ-UX-001 | 00-vision.md:184 | Тёплая интерактивность на оборудовании §3 главы 19 |
| REQ-KBD-001 | 14-keyboard.md:77 | Эквивалент каждой функции, доступной указателем |
| REQ-KBD-131 | 01-competitive-analysis.md:1130 | Все сценарии §8.2 без мыши, включая оставшиеся пять групп |

Старые 653,72 и 716,46 мс относятся к другой ревизии. Оба FAIL диагностического профиля сохраняются до повторного замера. В этой среде Python os.uname().release вернул 7.3.8-1-cachyos, в эталоне указано 6.18. Наличие нужного оборудования и настроек на другом стенде неизвестно. В ветке нет продукта DSH из dsh03.patch. Команда `python3 -B tests/keyboard/keymap_test.py` даёт 8 из 9, test_partition сообщает `clearTrash: expected one shortcut, found 0`. Уникальное наложение фрагментов HicsFileManager.qml в памяти позволило проверить разбор сочетаний, 9 из 9. Это проверка исходников. Запуск приложения и сборка в этой ветке исключены поручением.

## Лёгкие проверки

Из hics-files с TMPDIR=/var/tmp/dpfm/tmp, CARGO_TARGET_DIR=/var/tmp/dpfm/target-base, CARGO_INCREMENTAL=0 выполнены следующие команды.

| Команда | Наблюдение |
|---|---|
| `python3 -B qa/view-perf/startup_reports_test.py` | 3 теста. Проверены граница 400/401 мс, другой SHA-256, отсутствующая серия, повтор наблюдения, масштаб, Qt, GPU и повтор ключа |
| `python3 -B tests/keyboard/command_effects_test.py` | 5 тестов. Подмена байтов и имён TAR, остатки в корзине, неверный профиль, PDF и журнал. Вывод Poppler в этих тестах синтетический |
| `python3 -B tests/keyboard/km_test.py` | 12 тестов. Для пропуска и повтора маркера пересчитан SHA-256 журнала, отклоняется именно состав проверки |
| `bash -n qa/keyboard/preview.sh && bash -n qa/keyboard/extended.sh` | Синтаксис принят |
| `python3 -B qa/keyboard/equivalence.py --self-test` | 5 самопроверок |
| `python3 -B qa/keyboard/equivalence.py` | NOT PROVEN. 67 файлов, 549 точек, 73 без локального маршрута, 144 стандартных элемента без подтверждения, пробелов списка исключений 0. Анализ трёх QML из DSH в памяти также дал 73 и 144. Это кандидаты на проверку |
| `python3 -B scripts/test-oracles.py Oracles.test_warm_renderer_budget_and_complete_frames Oracles.test_chapter_four_drift Oracles.test_navigation_uses_the_first_content_swap` | Проверки реконструкции времени, профиля и навигации. Замеры продукта отсутствуют |

## Порядок интеграции

Сохранить чистый git rev-parse HEAD, журнал сборки, путь, SHA-256 каждого бинарника, окружение, код завершения и исходные файлы каждого прогона. Для debug и release использовать отдельные хеши одной ревизии. Установленные системные зависимости проверять через pkg-config Qt6Quick Qt6Test, системные c++, g++, bwrap, /usr/bin/pdfinfo и /usr/bin/pdftotext из Poppler. Rust использует Cargo.lock и локальный кэш рабочего пространства. Нужен также hics-fm-preview рядом с приложением. Полные команды сборки, Rust и проверки DesktopProgress приведены в [fast29-startup.md](fast29-startup.md), команды history_seek, all.sh и extended.sh в [fast29-keyboard-tests.md](fast29-keyboard-tests.md). Запускать под общей блокировкой QA у интегратора.

Для PERF и UX выполнить на каждой подготовленной паре тома и дисплея при каждом DPR. FS принимает ext4 и btrfs, DISPLAY_SIZE принимает 1920x1080 и 2560x1440, DPR принимает 1, 1.25 и 1.5. TMPDIR должен находиться на фактически проверяемом томе. Указать выделенный абсолютный сокет активного эталонного сеанса, журнал привязки монитора и тома, включённый explicit sync, драйвер, оборудование и частоту 60 Гц по §3. Имя файла только задаёт ожидаемую конфигурацию.

```bash
REPORT_PATH="${REPORT_DIR:?}/${FS:?}-${DISPLAY_SIZE:?}-${DPR:?}.json"
python3 -B scripts/view-perf.py "$binary" --warm-wayland "${WAYLAND_SOCKET_PATH:?}" --opengl --strict-warm --expected-sha256 "${APP_SHA256:?}" --expected-dpr "$DPR" > "$REPORT_PATH"
```

Сохранить JSON и код даже при превышении бюджета. После получения всех файлов выполнить `python3 -B qa/view-perf/startup_reports.py "$REPORT_DIR" "$APP_SHA256"`. Проверка читает 12 полных серий по 30 наблюдений на сценарий, заново вычисляет сводки через validate_warm, сверяет фактические Qt 6.9.x, NVIDIA GeForce RTX 3080, DPR и исключает повтор меток. Код 0 требует обеих медиан ≤400 мс в каждой серии. Перерасход вкладки остаётся в исходном exceeded. Поле reference_verified остаётся false до внешней сверки условий. Холодный старт не измеряется. Штатный script:view-perf запускает --quick offscreen, его одного недостаточно для обоих ID.

Для KBD интегратору согласовать в scripts/acceptance.py и scripts/test-oracles.py обе строки §13 из fast29-keyboard-tests.md и ровно один результат `PASS keyboard effects 10 77 120 121 123 124 125 126`. В extended.sh включены history, history-columns и commands. Для раздельной диагностики на свежем пути выполнить `bash qa/keyboard/preview.sh "$APP" "$OUT/commands" commands`. Журнал commands/preview.log и файлы приватного каталога повторно проверяются командой `python3 -B qa/keyboard/command_effects.py "$OUT/commands"`. Для допуска по журналам общей приёмки выполнить `python3 -B qa/keyboard/required.py "$RUN" --run-id "$RUN_ID" --app "$APP"` с собранными K-01…15 и M-01…15. Qt offscreen не покрывает реальные конфликты композитора. На Wayland с отключённой мышью проверить фокус и результат каждой операции, отдельно сопоставить результат со сценарием указателя.

Открытые группы §8.2.1–2 включают параметры вида, закладки и эквиваленты перетаскивания. Для §8.2.3 нужны пауза, частичные отказы, шаблоны и прочие операции. Для §8.2.4 нужны авторизация, монтирование и архивы помимо создания TAR. Для §8.2.5 остаются сохранённые запросы, теги и пользовательские свойства. Для §8.2.6 остаются расширения, порталы и интеграции. Сохранить результат на каждый маршрут. Пробу без реализации в текущем бинарнике оставить открытой.

## Проекты criteria и реестра

Ниже приведены добавления к четырём действующим матрицам. Для каждого ID соединить criteria существующей матрицы и matrix.criteria, сохранив прежние условия и результаты с их ревизиями. Поля build и review ниже относятся только к новым условиям. Для registry объединить оба списка evidence без повторов с текущей записью и сохранить её source, line и level. Для нового допуска заменить build, review, observed и verdict по фактическим протоколам. Все исходные обязательные этапы acceptance_contract.plan остаются в силе. Привязка probes показывает регистрируемые этапы. Для внешних замеров и ручных маршрутов обязательны также перечисленные выше отдельные материалы.

### REQ-PERF-176

```json
{
  "matrix": {
    "version": 1,
    "id": "REQ-PERF-176",
    "spec": "| REQ-PERF-176 | Старт приложения до интерактивности: ≤400 мс | MUST | F-09 | замер от `execve` до первого кадра |",
    "build": "Интеграционная сборка ожидается",
    "review": "Нужен независимый разбор прогона",
    "criteria": [
      {
        "condition": "Полная серия первого кадра одной сборки",
        "route": "Тёплый Wayland OpenGL, пустой HOME, exec_ns → first_swap_ns",
        "expected": "Медиана startup_ms ≤400 мс в каждой конфигурации §3",
        "check": "qa/view-perf/startup_reports.py и внешняя сверка стенда",
        "probes": [
          "script:view-perf"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "Первый подтверждённый ответ на ввод",
        "route": "После готовности пустой папки Ctrl+T, exec_ns → input_ns → response_ns",
        "expected": "Вкладка показана, медиана interactive_ms ≤400 мс на каждом эталонном профиле",
        "check": "qa/view-perf/probe.cpp, validate_warm и qa/view-perf/startup_reports.py",
        "probes": [
          "script:view-perf"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "Инициализация до создания окна",
        "route": "Запуск без аргументов и отказ хранилища",
        "expected": "Нет лишнего определения путей рабочего процесса, лимиты пулов сохранены, ожидание обеих задач чтения",
        "check": "cargo test --locked -p hics-fm-qt --lib с фильтрами из fast29-startup.md",
        "probes": [
          "rust:hics-fm-qt:index_worker::tests::only_valid_index_worker_resolves_profile",
          "rust:hics-fm-qt:pools::tests::bounded_pool_overrides",
          "rust:hics-fm-qt:tests::startup_reads_overlap_and_wait_for_provider_on_store_failure"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "Отложенная подписка и безопасный каталог отчётов",
        "route": "Простой, публикация прогресса, каталог с неверными правами и ссылкой",
        "expected": "До публикации нет наблюдателя, далее один, недоступный каталог и ссылка отвергнуты",
        "check": "qa/desktop-progress/late.cpp и cargo test --locked -p hics-fm-app crash::tests",
        "probes": [
          "script:desktop-progress",
          "rust:hics-fm-app:crash::tests::existing_report_directory_still_requires_private_permissions",
          "rust:hics-fm-app:crash::tests::linked_ancestor_cannot_receive_crash_state"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      }
    ]
  },
  "registry": {
    "id": "REQ-PERF-176",
    "source": "docs/spec/01-competitive-analysis.md",
    "line": 1148,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "crates/hics-fm-app/src/main.rs",
      "crates/hics-fm-app/src/crash.rs",
      "crates/hics-fm-qt/src/lib.rs",
      "crates/hics-fm-qt/src/index_worker.rs",
      "crates/hics-fm-qt/src/pools.rs",
      "crates/hics-fm-qt/cpp/desktop_progress.cpp"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-PERF-176.json",
      "docs/implementation/audits/fast29-startup-admission.md",
      "qa/view-perf/probe.cpp",
      "scripts/view-perf.py",
      "scripts/view_perf_oracle.py",
      "qa/view-perf/startup_reports.py",
      "qa/view-perf/startup_reports_test.py",
      "rust:hics-fm-app:crash::tests::existing_report_directory_still_requires_private_permissions",
      "rust:hics-fm-app:crash::tests::linked_ancestor_cannot_receive_crash_state",
      "rust:hics-fm-qt:index_worker::tests::only_valid_index_worker_resolves_profile",
      "rust:hics-fm-qt:pools::tests::bounded_pool_overrides",
      "rust:hics-fm-qt:tests::startup_reads_overlap_and_wait_for_provider_on_store_failure",
      "script:desktop-progress",
      "script:view-perf"
    ],
    "remaining": "Повторить диагностику, Rust и полные серии запуска на эталоне с проверкой обеих медиан."
  }
}
```

### REQ-UX-001

```json
{
  "matrix": {
    "version": 1,
    "id": "REQ-UX-001",
    "spec": "| REQ-UX-001 | Приложение MUST запускаться и быть интерактивным ≤ 400 мс на референсном железе (тёплый старт). | MUST |",
    "build": "Интеграционная сборка ожидается",
    "review": "Нужен независимый разбор прогона",
    "criteria": [
      {
        "condition": "Первый подтверждённый ответ на ввод",
        "route": "После готовности пустой папки Ctrl+T, exec_ns → input_ns → response_ns",
        "expected": "Вкладка показана, медиана interactive_ms ≤400 мс на каждом эталонном профиле",
        "check": "qa/view-perf/probe.cpp, validate_warm и qa/view-perf/startup_reports.py",
        "probes": [
          "script:view-perf"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "Полная серия первого кадра одной сборки",
        "route": "Тёплый Wayland OpenGL, пустой HOME, exec_ns → first_swap_ns",
        "expected": "Медиана startup_ms ≤400 мс в каждой конфигурации §3",
        "check": "qa/view-perf/startup_reports.py и внешняя сверка стенда",
        "probes": [
          "script:view-perf"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      }
    ]
  },
  "registry": {
    "id": "REQ-UX-001",
    "source": "docs/spec/00-vision.md",
    "line": 184,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "crates/hics-fm-app/src/main.rs",
      "crates/hics-fm-app/src/crash.rs",
      "crates/hics-fm-qt/src/lib.rs",
      "crates/hics-fm-qt/src/index_worker.rs",
      "crates/hics-fm-qt/src/pools.rs",
      "crates/hics-fm-qt/cpp/desktop_progress.cpp"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-UX-001.json",
      "docs/implementation/audits/fast29-startup-admission.md",
      "qa/view-perf/probe.cpp",
      "scripts/view-perf.py",
      "scripts/view_perf_oracle.py",
      "qa/view-perf/startup_reports.py",
      "qa/view-perf/startup_reports_test.py",
      "script:view-perf"
    ],
    "remaining": "Повторить диагностику, подтвердить готовность и реакцию в пределах 400 мс на тёплом эталоне."
  }
}
```

### REQ-KBD-001

```json
{
  "matrix": {
    "version": 1,
    "id": "REQ-KBD-001",
    "spec": "| REQ-KBD-001 | Ни одна функция MUST NOT быть доступна только мышью. | MUST |",
    "build": "Интеграционная сборка ожидается",
    "review": "Нужен независимый разбор прогона",
    "criteria": [
      {
        "condition": "Сопоставление команд и результата для каждого элемента",
        "route": "Полный инвентарь, K и M на одной сборке, отдельный разбор стандартных элементов",
        "expected": "Для каждой функции совпадают эффект и доступность, ни одного необъяснённого пропуска",
        "check": "qa/keyboard/equivalence.py и qa/keyboard/required.py с журналом соответствий",
        "probes": [
          "script:keyboard-routes",
          "script:keyboard-extended",
          "gui:KEYS",
          "gui:PALETTE"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "§13 строки 39, 86 и 87",
        "route": "Alt+Down в обычном режиме и Columns, Ctrl+F1, Ctrl+M и F10 → Go → Forward и Back",
        "expected": "После отмены история сохранена, после Enter совпадают курсор, URI и дочерняя строка, фокус возвращается, справка называет адрес",
        "check": "qa/keyboard/history.cpp, журналы history и history-columns",
        "probes": [
          "script:keyboard-extended",
          "gui:COLUMNS",
          "gui:KEYS"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "§13 строки 120, 121 и 123–126",
        "route": "Ctrl+Alt+K, Ctrl+Alt+D, Ctrl+Alt+Shift+E/R/I и Ctrl+P",
        "expected": "Изменены тема и высота, отмена сохраняет привязки, сброс и импорт меняют их после подтверждения, PDF A4 и TOML соответствуют профилю",
        "check": "qa/keyboard/commands.cpp и qa/keyboard/command_effects.py",
        "probes": [
          "script:keyboard-extended",
          "script:shortcut-remap",
          "script:shortcut-matrix",
          "gui:KEYS"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "§13 строки 10 и 77",
        "route": "Ctrl+A → Ctrl+Alt+A, Ctrl+Shift+Delete, отмена и повторное подтверждение",
        "expected": "TAR содержит ровно исходный файл, очистка только после подтверждения, корзина и сведения пусты, фокус в виде",
        "check": "qa/keyboard/preview.sh в режиме commands, сверка файлов и журнала",
        "probes": [
          "script:keyboard-extended",
          "gui:TRASH"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      }
    ]
  },
  "registry": {
    "id": "REQ-KBD-001",
    "source": "docs/spec/14-keyboard.md",
    "line": 77,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "qml/Hics/Files/HicsFileManager.qml",
      "qml/Hics/Files/KeyEditor.qml",
      "qml/Hics/Files/TrashPanel.qml"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-KBD-001.json",
      "docs/implementation/audits/fast29-startup-admission.md",
      "qa/keyboard/history.cpp",
      "qa/keyboard/commands.cpp",
      "qa/keyboard/command_effects.py",
      "qa/keyboard/required.py",
      "tests/keyboard/km_test.py",
      "tests/keyboard/command_effects_test.py",
      "gui:COLUMNS",
      "gui:KEYS",
      "gui:PALETTE",
      "gui:TRASH",
      "script:keyboard-extended",
      "script:keyboard-routes",
      "script:shortcut-matrix",
      "script:shortcut-remap"
    ],
    "remaining": "Проверить все функции указателя, 73 кандидата и 144 стандартных элемента, приложить сопоставленные результаты K и M."
  }
}
```

### REQ-KBD-131

```json
{
  "matrix": {
    "version": 1,
    "id": "REQ-KBD-131",
    "spec": "| REQ-KBD-131 | Полная работа без мыши: любой сценарий §8.2 достижим с клавиатуры | MUST | §4/80 | прогон сценариев с отключённой мышью |",
    "build": "Интеграционная сборка ожидается",
    "review": "Нужен независимый разбор прогона",
    "criteria": [
      {
        "condition": "Карта §13 на объединённой ревизии",
        "route": "CASES.md, EXCEPTIONS.md и запуски all.sh и extended.sh",
        "expected": "95 строк, 103 события, 13 маршрутов приложения и 18 обоснованных исключений, повторов и пропусков нет",
        "check": "qa/keyboard/keymap.py и qa/keyboard/required.py",
        "probes": [
          "script:keyboard-routes",
          "script:keyboard-extended",
          "gui:KEYS"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "§13 строки 39, 86 и 87",
        "route": "Alt+Down в обычном режиме и Columns, Ctrl+F1, Ctrl+M и F10 → Go → Forward и Back",
        "expected": "После отмены история сохранена, после Enter совпадают курсор, URI и дочерняя строка, фокус возвращается, справка называет адрес",
        "check": "qa/keyboard/history.cpp, журналы history и history-columns",
        "probes": [
          "script:keyboard-extended",
          "gui:COLUMNS",
          "gui:KEYS"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "§13 строки 120, 121 и 123–126",
        "route": "Ctrl+Alt+K, Ctrl+Alt+D, Ctrl+Alt+Shift+E/R/I и Ctrl+P",
        "expected": "Изменены тема и высота, отмена сохраняет привязки, сброс и импорт меняют их после подтверждения, PDF A4 и TOML соответствуют профилю",
        "check": "qa/keyboard/commands.cpp и qa/keyboard/command_effects.py",
        "probes": [
          "script:keyboard-extended",
          "script:shortcut-remap",
          "script:shortcut-matrix",
          "gui:KEYS"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      },
      {
        "condition": "§13 строки 10 и 77",
        "route": "Ctrl+A → Ctrl+Alt+A, Ctrl+Shift+Delete, отмена и повторное подтверждение",
        "expected": "TAR содержит ровно исходный файл, очистка только после подтверждения, корзина и сведения пусты, фокус в виде",
        "check": "qa/keyboard/preview.sh в режиме commands, сверка файлов и журнала",
        "probes": [
          "script:keyboard-extended",
          "gui:TRASH"
        ],
        "verdict": "NOT RUN",
        "observed": "Нет прогона объединённой ревизии."
      }
    ]
  },
  "registry": {
    "id": "REQ-KBD-131",
    "source": "docs/spec/01-competitive-analysis.md",
    "line": 1130,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "qml/Hics/Files/HicsFileManager.qml",
      "qml/Hics/Files/KeyEditor.qml",
      "qml/Hics/Files/TrashPanel.qml"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-KBD-131.json",
      "docs/implementation/audits/fast29-startup-admission.md",
      "qa/keyboard/history.cpp",
      "qa/keyboard/commands.cpp",
      "qa/keyboard/command_effects.py",
      "qa/keyboard/required.py",
      "tests/keyboard/km_test.py",
      "tests/keyboard/command_effects_test.py",
      "gui:COLUMNS",
      "gui:KEYS",
      "gui:TRASH",
      "script:keyboard-extended",
      "script:keyboard-routes",
      "script:shortcut-matrix",
      "script:shortcut-remap"
    ],
    "remaining": "Пройти без мыши все пять оставшихся групп §8.2.1–6 и проверить маршруты DSH на общей сборке."
  }
}
```

## Диагностика cf282 после bedc97ea

В переданном cf282.log прошли navigation, history и history-columns. Для commands есть только первая отметка настроек и шесть сообщений о цикле actions в ActionRegistry, далее FAILED commands. В live282/commands/config/hics-fm на диске совпадают профиль dolphin с fullscreen Ctrl+Shift+Y, JSON версии 1, theme_mode 1 и compact_rows true. Точка остановки после записи JSON по старому журналу не установлена.

Сверка с 4d83b264 через git show подтвердила 16 objectName для команд, клавиши, фокус отмены сброса и возврат в shortcutList, формат _scheme и предпросмотр импорта. Проверка исходника через python3 -B подтвердила сохранение 16 ожиданий с лямбдами, 16 вызовов key с Qt::Key, 13 условий аварийного выхода и четырёх маркеров. Добавлены немедленный вывод stderr до qFatal, клавиша до отправки, границы ожидания, смены фокуса, готовность настроек, схема и сообщение редактора. Повторить на новой сборке командой `bash qa/keyboard/preview.sh "$APP" "$OUT/commands-cf282-retry" commands` и сохранить полный preview.log. C++ и GUI здесь не запускались. Новых оснований для met нет.

## REQ-KBD-131 §8.2.2 после cf306

По сообщению интегратора, commands прошёл в cf306. Протокол и SHA здесь не проверялись. Новая проба проверяет раздел закладок в двух процессах с одним изолированным профилем. Она дополняет прежние сценарии 21 и 22 недоступной закладки и закрепления архива. Маршрут привязан к REQ-SRC-101 и части REQ-SRC-102. В действующую группу §8.2.1–2 для REQ-KBD-131 добавить следующее условие.

| Поле | Проект |
|---|---|
| condition | Сохранение состояния раздела и изменение закладок с клавиатуры |
| route | F6, Home, ↓, F2 с Escape и Enter, Alt+↑, ← к заголовку и ← для сворачивания. После перезапуска →, ↓, Delete, возврат к оставшейся закладке и Enter |
| expected | Отмена оставляет имя second, подтверждение сохраняет renamed и прежний URI. Выбранная строка поднимается на одну позицию. Маска 2 и порядок переживают перезапуск. После раскрытия маска 0. Удаление child сохраняет оба файла. Открывается second с единственной строкой file:///work/home/second/other.txt и фокусом в виде |
| probes | script:keyboard-extended, gui:KEYS. Отдельно нужен прогон Wayland без мыши |
| check | qa/keyboard/bookmarks.cpp, qa/keyboard/bookmarks.py, журналы edit.log и reopen.log, config/hics-fm внутри edit |
| verdict | NOT RUN |

В ветке прошли `bash -n qa/keyboard/surfaces.sh`, `bash -n qa/keyboard/extended.sh`, `python3 -B tests/keyboard/bookmarks_test.py` (3 синтетические проверки сохранённых результатов) и `git diff --check`. Сверены обработчики PlacesSidebar и BookmarkEditor и порядок по числовому order в bookmarks.rs. Сборка и запуск GUI остаются у интегратора.

На интеграционной сборке выполнить `bash qa/keyboard/surfaces.sh "$APP" "$OUT/bookmarks" bookmarks` в новом каталоге или общий extended.sh. Нужны те же Qt6Quick, Qt6Test, g++, bwrap и Python 3.11+. В script:keyboard-extended сохранить по одному результату `PASS bookmarks cancel rename reorder collapse` и `PASS bookmarks restore expand delete navigate focus`. Проверка первой фазы выполняется до второй записи профиля. Наличие обоих итоговых маркеров без проверки журнала и кода возврата не подтверждает прохождение. Остальные сценарии §8.2 остаются открытыми.

## REQ-KBD-131 §8.2.2 и §8.2.5. Вкладки и область поиска

База a0307e4c. В navigation-keys.cpp уже есть Ctrl+Alt+↑, Ctrl+Shift+D, восстановление и переход вперёд. В tabs.cpp были перемещение влево и закрытие соседей. Сравнение URI не различало копии одной папки. В search.cpp уже есть два отдельных профиля с индексом и без него, сохранение запроса и открытие результата. Эти пробы не подтверждали переход между областями одного запроса. Файл search.cpp оставлен без изменений.

| Условие | Маршрут и наблюдаемый результат | Пробы | Статус |
|---|---|---|---|
| REQ-NAV-102, идентичность дубликата | Через палитру открыть Tab actions, переместить вправо и обратно. Сравнить весь порядок jumpLists.key, уникальность и активный индекс. После закрытия слева нажать Ctrl+Shift+Tab и Ctrl+Tab между крайними вкладками с одним URI. После закрытия справа остаётся ключ копии | script:keyboard-extended, gui:KEYS | NOT RUN |
| REQ-SEARCH-112, явный обход и область | В копии открыть Ctrl+Shift+F, ввести scope. Tab и Space включают обход без индекса. Shift+Tab и Space переключают на Home и обратно. В поддереве виден только file:///work/home/a/scope/c/scope, в Home также file:///work/home/a/scope. Сравнить списки URI с учётом повторов, число строк, indexed, предупреждение и корень. Escape возвращает фокус в ту же вкладку | script:keyboard-extended, gui:SEARCH | NOT RUN |

Локально прошли `bash -n qa/keyboard/tabs.sh`, `git diff --check` и проверка встроенного анализатора tabs.sh через python3 -B с временным журналом. Полный набор трёх строк из tabs.cpp принят. Перестановка, удвоение и три одиночных пропуска отклонены. Сверены имена элементов SearchDialog и индексы команд locationTabMenu. Бинарник и GUI в этой ветке не запускались. Интегратору выполнить `bash qa/keyboard/tabs.sh "$APP" "$OUT/tabs-scope"` с новым каталогом либо общий extended.sh. Сохранить tabs.log и код возврата. Эти маршруты не закрывают остальные условия §8.2 или работу без мыши на Wayland.
