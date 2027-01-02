# REQ-KBD-001 · §13 №99 · возврат к метке

База 6d58b08360c4d548913715248a3d4ec8c0ced216. В kbd11/vim-keys/vim-keys.log
переход в /work/home выполнен, но cursorRow равен 0 при ширине ряда 7.
Исходный лог не содержит URI выделения или последовательности сигналов.

В model/listing.rs begin_listing синхронно меняет location. Пока вызов
navigateTo не вернулся, onLocationChanged успевал поставить pendingReturn
с ранее сохранённой строкой 0. Когда finishSearchHit выполнялся первым,
он очищал pendingSearchHit и разрешал отложенной истории затереть метку.
При предварительной выдаче из кэша после finish_listing также запускается
обязательное обновление.

FileView резервирует явный переход до navigateTo. Он имеет приоритет
над историей и временным курсором обновления. Перед выбором выполняется
forceLayout, затем индекс синхронизируется с viewport. Незавершённая
проекция повторяет поиск после filterStateChanged. Проверка снимка
и отмена по новому вводу сохранены. Путь общий с переходом к результату поиска.
Проба повторно сверяет курсор и URI после отложенного события Qt.

## Проверки

- В изолированной JS-модели вызваны функции из FileView обеих ревизий
  с синхронным onLocationChanged, затем finishSearchHit до restoreDirectoryHistory.
  На базе курсор 0, после исправления 7. Та же пара результатов при
  промежуточном refreshing и ответе -1. При замене объекта (-2) и новом
  вводе курсор остался 0. Это воспроизведение порядка вызовов на модели,
  не подтверждение конкретной последовательности в kbd11.
- `g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/vim-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test)` прошла.
- `/usr/lib/qt6/bin/qmlformat qml/Hics/Files/FileView.qml | wc -c` с pipefail дал 216958 байт.
- `python3 -B -c 'import runpy; print(len(runpy.run_path("scripts/check-qml-order.py")["inversions"]("qml/Hics/Files/FileView.qml")))'`.
  Списки inversions базы и патча совпали полностью, по 244 записи.
- `git diff --cached --check` прошла.

## Интегратору

Дельта от 6d58b083 независима от d16925f9, его не включает.
На новой сборке APP с Qt6Quick, Qt6Test, g++ и bwrap выполнить

```bash
out=$(mktemp -d /var/tmp/dpfm/tmp/vim-return-XXXXXXXX)
flock -w 900 /var/tmp/dpfm/qa.lock bash qa/keyboard/vim-keys.sh "$APP" "$out/run"
```

Ожидаются код 0 и единственный маркер
`PASS vim-keys rectangle shrink mark local return`.
GUI и повтор kbd11 здесь не запускались. Статус met не присваивался.
