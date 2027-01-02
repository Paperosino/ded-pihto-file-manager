# REQ-UX-003 · Отмена ожидания авторизации владельца

База 6030a8fad6cbf88d01d075bd05222582a509c8f1. Целевое условие из bbf00bcc, fast29-ux003-run419.md, строки 362–371. Прежняя проба scripts/test-ownership-gui.py отменяет редактирование до Apply либо проверяет недоступную шину. Гостевые --gui и --gui-partial отвечают на запрос паролем. Отмена prompt-cancel в проверке политики идёт из отдельного клиента без измерения кадра APP.

У OwnershipDialog текст ожидания был после полей внутри ScrollView. Его видимость зависела от прокрутки и отложенного reveal. Время первого кадра прежнего диалога не измерялось. Теперь статус находится рядом с Stop в неподвижной нижней строке. Используются Note, существующая кнопка, токены темы, BusyIndicator и объявление для доступности. При сокращённом движении остаются текст и кнопка. Результат с фактическими счётчиками появляется после ответа клиента.

## Интегратору

Запуск из hics-files под qa.lock и обычными лимитами гостевого стенда OWNERSHIP.md. Нужны существующие KVM, ядро с virtio и ext4, QEMU, debugfs, Qt6Quick, polkit, pkttyagent, systemd и busctl. Подготовить на одной ревизии новый закрытый каталог HICS_OWNERSHIP_BUILD вида /var/tmp/dpfm/ownership-… на btrfs с tmp, debug/hics-fm-app и нативными целями в native. Не запускать /exercise отдельно. Стенд использует одноразовый диск без сети и общих каталогов.

```bash
set -euo pipefail
base=${HICS_OWNERSHIP_BUILD:?}
unset OWNERSHIP_OUTPUT
export TMPDIR="$base/tmp"
git rev-parse HEAD
sha256sum "$base/debug/hics-fm-app" "$base/native/native/ownership/"{hics-fm-helper,ownership-guest-client}
python3 -B qa/ux-owner/test_check.py
bash scripts/test-ownership-guest.sh --gui-cancel
```

Сохранить stdout, stderr и все пять guest-gui-cancel.{log,pending.png,png,payload,stat}. Просмотреть оба PNG. Нужны нулевой код и точные маркеры. В stdout проверяющего скрипта ожидаются три строки с фактическими целыми числами вместо N, F и M.

```text
UX003 owner stop ready_ns=N frame_ns=F
OWNER prompt_held_ms=M
PASS UX003 owner authorization stopped, file unchanged on disk
```

Дополнительно в guest-gui-cancel.log обязательны отдельные строки `PASS ownership guest GUI stopped changed=0 errors=0 closed` и `OWNERSHIP_GUI_CANCEL_PASS`. Одного финального маркера недостаточно.

## Матрица маршрута

| Условие | Действие | Требуемое наблюдение |
|---|---|---|
| Видимый прогресс и отмена к 200 мс | Штатный плагин в APP открывает свойства file2.txt, вводит UID/GID 2102 и нажимает Apply. Общий ProgressFrame стартует перед нажатием. | afterAnimating фиксирует текст ожидания и доступную Stop с проверкой размеров, видимости и обрезки. Первый следующий frameSwapped удовлетворяет 0 < N ≤ F ≤ 200000000 нс. |
| Действительно задержанная авторизация | Вход pkttyagent остаётся открытым без передачи пароля. Плагин наблюдает приглашение Password и удерживает не менее 500 мс. | M ≥ 500. CheckAuthorization для org.hics.files.chown относится к исходному отправителю и дескриптору. От него до Cancel по времени мониторов шины не менее 500000 мкс. |
| Остановка и выход | Щелчок Stop, подтверждение от помощника, Close, выход APP. | Тот же клиент послал Cancel тому же помощнику. CancelCheckAuthorization от помощника совпал с исходным токеном polkit. На экране остановка, 0 изменений, 0 ошибок. После закрытия нет pending. |
| Файл после ухода | Сверка в госте после выхода APP, затем независимое чтение образа через debugfs. | Исходные dev, inode, UID/GID 2101:2101, режим, число ссылок, длина, mtime и ctime сохранены. С образа сверены inode, тип, UID/GID и точные байты second file. |

## Доступная проверка и остаток

Локально прошли python3 -B qa/ux-owner/test_check.py (3 теста анализатора, включая 14 отрицательных случаев с синтетическими полями), python3 -B scripts/ownership-guest/test_gui_verify.py docs/implementation/audits/OWNER-FD-GUI-KVM-bf6ed6b9.txt (16 отрицательных контролей старой записи), bash -n для обоих изменённых сценариев, qmldom --dump-ast для OwnershipDialog, python3 -B scripts/check-translations.py и git diff --check. C++ проверен только на синтаксис до класса с метаданными moc через g++ -fsyntax-only, без артефактов сборки.

Живой запуск APP и гостя здесь не выполнялся. До получения измерения, трассы, образцов файла и просмотра кадров на интеграционном SHA условие остаётся BLOCKED. Проба измеряет первый кадр Qt offscreen software в госте. Она не доказывает физический вывод на монитор, работу всех локалей, отмену уже начатой рекурсивной записи или остальные условия REQ-UX-003.
