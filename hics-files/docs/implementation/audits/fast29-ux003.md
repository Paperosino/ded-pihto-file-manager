# REQ-UX-003 · отмена в двух панелях, восстановление и права

База 93502b91bd7ed27f087cf906b7ee066407e6cf79. Исходный текст docs/spec/00-vision.md:186 распространяется на любую операцию дольше 200 мс. По критериям измеряется время от команды до первого кадра с видимым прогрессом и доступной отменой. Завершение уже начатого системного вызова после команды остановки допустимо. Само число 200 мс не означает предельной длительности этого вызова.

## Сверка

* В центральной матрице строки 1–3 опираются на старые запуски. Строка 4 требует первичного открытия и отложенного F5 поочерёдно в двух панелях. Режимы 1–4 smoke_listing_cancel.inc использовали только folderView. gui:SPLIT и тест Pending отдельно не показывают отмену при реальном отложенном чтении в каждой панели.
* Строка 7 объединяет корзину, права, ACL и MIME. По docs/implementation/sessions/20261225T182913Z.md после сбоя подтверждения остановки восстановления на cf379–383 прошли cf389 на APP cf387. Время первого кадра восстановления кнопкой и Escape 141,17 и 135,58 мс. Для прав в сессии есть результат без индивидуальных времён. Это сведения из записи сессии, без повторного анализа исходных PNG. cf402 остановился на отключении архива, cf405 проверил его отдельно. Единой квитанции нет.
* В qa/restore-progress/probe.cpp отсчёт начинается перед click при удержании чтения trashinfo. Проверяется явная остановка до снятия барьера. В qa/permissions-progress/probe.cpp отсчёт начинается перед нажатием, режим 0700 уже записан перед отменой. После возврата проверяется реальный результат. Оба используют ProgressFrame с afterAnimating и первым frameSwapped, 0 < ready_ns ≤ frame_ns ≤ 200000000. Подтверждение остановки фиксируется отдельно. Для этих маршрутов существующие пробы сохранены, добавлено связывание с SHA-256 APP до и после запуска.
* В кандидате матрицы в inbox разделены подтверждения восстановления и прав. Указаны точные команды обязательных script:restore-progress и script:permissions-progress в check. Их планирует cancel_admission.mandatory. Проверка matrix_errors ищет имена скриптов буквально в acceptance.py, где эти команды импортированы через cancel_admission.commands. Поэтому в probes у этих строк указаны соответствующие GUI-сценарии. Отдельно проверено присутствие обеих стадий в фактическом плане. Кандидат содержит 11 условий, все требуют запуска на общей ревизии. Критерии MIME, записи данных и полное покрытие остаются открыты.

## Добавленная проба

Обычный script:listing-cancel сохраняет режимы 1–4 и добавляет 11–14 для левой, 21–24 для правой панели. В каждом отдельном профиле Ctrl+Alt+E открывает две панели. Для левой используется Shift+F6. Контролируется реальная активная модель. Единицы и двойки проверяют Enter, тройки и четвёрки — F5 во время сортировки. Для воспроизводимости вызывается штатный sortBy с теми же параметрами, затем посылается клавиша до возврата в цикл событий. Проверка требует sorting и отсутствие немедленного refresh. Отсчёт начинается перед клавишей и включает ожидание допуска. Это управляемое воспроизведение очереди, длительная сортировка произвольной продолжительности не проверена.

Сохраняются проверки блокировки statx, кнопки и Escape, позднего ответа, снимка и повтора. Отдельно проверяются URI, курсор, число выделенных строк, отсутствие сбросов и структурных изменений соседней модели. Кадр допускается при 175000000 ≤ ready_ns ≤ frame_ns ≤ 200000000. Для каждой панели проверяются порядок меток, единственное действие и три PNG. Сигнал Qt в offscreen не подтверждает физический вывод на монитор.

## Локальные проверки из hics-files

Прошли три теста журналов с подменами панелей, времени и порядка, 17 проверок маршрутов, 10 проверок допуска. Статическая сверка нашла 96 маршрутов без пропущенных связей. План UX содержит 43 стадии и 14 GUI-сценариев. Синтаксис фрагмента SmokeProbe проверен отдельно с заголовками Qt и проекта. Первый локальный ввод для g++ не включал smoke_result.h, после добавления реального заголовка проверка прошла.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
for s in qa/{permissions-progress,restore-progress,listing-cancel}/run.sh; do bash -n "$s"; done
python3 -B qa/cancel-routes/test_actions.py
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancel-admission.py --integrated
python3 -B scripts/check-cancellation-routes.py --gaps
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only -x c++ -Icrates/hics-fm-qt/cpp $(pkg-config --cflags Qt6Quick) - <<'CPP'
#include "application.h"
#include "smoke_result.h"
#include <QQuickWindow>
#include <QQuickItem>
#include <QCoreApplication>
#include <QFileInfo>
#include <QMouseEvent>
#include <QKeyEvent>
void hics::SmokeProbe::check() {
    auto* root=m_engine.rootObjects().value(0);
    auto* model=root ? root->findChild<QObject*>("folderModel") : nullptr;
    auto* window=qobject_cast<QQuickWindow*>(root);
#include "smoke_listing_cancel.inc"
(void)observeCancelFrame;
}
CPP
git diff --cached --check
```

## Команды интегратору

Из hics-files с приложением, пересобранным со smoke_listing_cancel.inc на общей ревизии. Под блокировкой QA с дисковой ФС с ACL, bwrap, dbus-run-session, Qt6Quick, Qt6Test, g++, cc, pkg-config и Python с Pillow. Использовать уже запланированные стадии на том же SHA. При отдельной диагностике выполнить

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
out=$(mktemp -d "$TMPDIR/ux003.XXXXXXXX")
git rev-parse HEAD > "$out/revision"
for route in listing-cancel restore-progress permissions-progress; do
    bash "qa/$route/run.sh" "$app" "$out/$route" | tee "$out/$route.log"
    cmp "$out/listing-cancel/app.sha256" "$out/$route/app.sha256"
done
python3 -B - "$out" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0,"scripts")
import cancel_admission
for name in ("permissions-progress", "restore-progress"):
    cancel_admission.audit("script:"+name, (Path(sys.argv[1])/(name+".log")).read_text())
PY
```

Для отладки только восьми новых случаев допускается третий аргумент split у qa/listing-cancel/run.sh с новым каталогом. Он не заменяет полную стадию. Требуются 12 успешных режимов обычного запуска, две отмены восстановления с ACK, три для mode, acl и acl-escape, сохранённые снимки и неизменная сборка. Сборку, GUI, удержание системных вызовов и полную приёмку здесь не запускали. Реестр, центральные критерии и протоколы не менялись.
