# Сохранение retained selection при Tree rename

Нормативная основа: `13-interaction.md` §4.4, REQ-SEL-028/029/031 и §4.5,
REQ-SEL-034. Скрытый выбор сохраняется при смене проекции; rename сохраняет выбор
объекта и фокус. ТЗ не описывает отдельный алгоритм миграции скрытого поддерева;
сохранение frozen receipts реализует эти инварианты без захвата replacement.

## Контракт

В prepareTreeRename фиксируются owner Arc и SelectionRename token. После
подтверждённой операции допустим только прежний owner и navigation epoch.
Переносятся сохранившиеся исходные identity receipts из admission; URI переписываются
по сырым байтам и границе компонента. Identity потомка не доказывается identity
родителя: старый receipt сохраняется, последующее полное наблюдение child listing
отбрасывает replacement. Выбор, снятый пользователем, не восстанавливается.
Повторно выбранный тот же identity следует за физическим объектом.

Старая destination receipt уступает подтверждённому no-replace rename; более новая
пользовательская destination receipt сохраняется, obsolete source receipt удаляется.
Более новые cursor/anchor не перезаписываются; даже тот же старый URI может остаться
вне проекции. Preview base переносится независимо, чтобы cancel не воскресил старые
пути. Expansion по-прежнему переписывает текущее состояние, не старый снимок.
Существующий exact rename_receipt для других callers не изменён.

## Проверка до исправления

Новая проба выполняет физические child click → twisty collapse → Ctrl parent click.
Перед rename видим один выбранный родитель, retained count равен двум. После rename
ветка остаётся свёрнутой, затем физически раскрывается. Проверяются исходные
identity receipts обоих объектов, новые URI, родительский lead/cursor, namespace,
bytes/inode и точный journal внешним Python oracle; prefix sibling не изменяется.

На старой production-логике первые четыре случая PASS, directory-retained-F2
падает на stage24: `expanded rename did not preserve exact descendant receipt and
parent lead/cursor`. Лог: `/var/tmp/dpfm/rename-subtree-red-en.log`.
Это контролируемый сценарий выбора, не редкая файловая race.

## Результат после исправления

Десять GUI случаев PASS в normal en и ru+narrow+reduced; новые retained cases
проверены через F2 и меню. Manifests: `/var/tmp/dpfm/evidence-tree-rename-selection-20261129/rename-subtree-green-en/result.json`
и `/var/tmp/dpfm/evidence-tree-rename-selection-20261129/rename-subtree-green-ru/result.json`. Просмотрены ru context/editor/
result и en result; геометрия и общий HICS-контрол не менялись. Это offscreen Qt
software, не доказательство native compositor/IME/AT-SPI.

Шесть новых core unit checks охватывают raw bytes/component sibling, preview до и
после admission, removed/replaced/reselected receipt, новый cursor, stale/new target
collision и navigation epoch. Owner Arc проверяется production guard, отдельная
runtime подмена owner в этом наборе не выполнялась.

Общий disk-only suite: 767 libtest ok, ignored=0, пять сообщений conditional SKIPPED
(включая self-test helper, не пять точно подсчитанных пропущенных тестов), audit PASS.
Лог `/var/tmp/dpfm/rename-subtree-suite.log`. Вторая дисковая ФС задана явно.
Строгий workspace/all-targets/all-features Clippy с -D warnings PASS
(`/var/tmp/dpfm/rename-subtree-clippy2.log`): первый запуск выявил два лишних
заимствования closure, они удалены без изменения логики. Унаследованные C++
compiler warnings остаются; это не заявление о zero-warning C++ build.
Static requirements/translations/motion/contrast/symbols и fmt/diff checks PASS.
Python suite gate self-tests: 7 PASS; qt-wayland-runtime tooling: 10 PASS.
Ни один статус требования не повышен на основании этого узкого сценария.

## Границы

Полный row-inline editor, native IME/compositor/accessibility, syscall identity race
и все виды/операции этим срезом не закрываются. Конфликты receipts, более поздние
намерения и preview проверяются отдельно в core; не выдаются за GUI reproduction.

После визуального просмотра собственные PNG/фикстуры удалены, логи/manifests
сохранены в указанном evidence-каталоге. Общий target cache сохранён.
