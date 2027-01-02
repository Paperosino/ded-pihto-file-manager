# Метаданные галереи и локализация отчёта — 30.11.2026

Приняты два изменения продукта: supporting pane с именем/типом/размером/датой
галереи и локализованные счётчики отчёта копирования. В широком окне метаданные
справа; в узком содержимое переносится под превью с одним внешним владельцем
вертикальной прокрутки. Отдельный ScrollView широкой панели использует публичный
Control.wheelEnabled; в узком режиме он не перехватывает внешнее колесо.
Токены, строки ru/en/qps и поставляемые QM обновлены.

Источник композиции: [Google supporting-pane guidance](https://developer.android.com/develop/adaptive-apps/guides/build-a-supporting-pane-layout)
описывает основной и дополнительный контент рядом в широком окне; узкий reflow
является адаптацией для этого desktop UI.
[Qt Control wheelEnabled](https://doc.qt.io/qt-6/qml-qtquick-controls-control.html#wheelEnabled-prop)
и исходник qtdeclarative v6.12.0 qquickscrollview.cpp:650–655 объясняют
потребление Wheel внутренним ScrollView. Размер pane и breakpoint вынесены в Theme.

Report counts форматируются через Format.number. Байты/u128 не переводятся в
JS Number. Синтетическая проверка вызывает настоящий QML fullText для 12 345
шагов в ru/en; это не доказательство отображения такого числа в summary.
Дополнительно настоящий RU narrow workflow отчёта прошёл результаты, раскрытие,
поиск, экспорт, ошибки сохранения и повторную загрузку. Click helper теперь ждёт
frame после прокрутки, попадает в clip и проверяет URI нажатой строки. Прежний
код мог нажать offscreen первый Details и сравнивал результат всегда с rows[0].

Колонки: усилена только проверка существующего Left/Right cached return —
QObject/receipt/cursor/scroll/namespace; новой функции в этом срезе нет.

Проверено одним общим проходом: app build, 778 libtest ok, strict Clippy, fmt,
requirements/translations/motion/contrast/symbols. Пять SKIPPED helper messages
сохраняют прежние ограничения покрытия. После локальных правок UI/fixtures
повторены app build и затронутые GUI сценарии вместо повторения всего Rust suite.
Gallery main/thumbnail pixel, next/properties/zoom, refresh/sort, narrow reduced
и существующий narrow rename/wheel/refresh/Escape PASS. Кадры просмотрены.

EXIF, размеры изображения, video/PDF и media fallback этим не завершены. Полная
матрица scale/RTL/AT/native input и глобальный I18N audit остаются открыты.
Ни один статус met не добавлен.

App SHA256: 967eada824f6e9076d8cbc44b75f6ef3ed9e03ee461762339dded20763598392
Evidence: /var/tmp/dpfm/evidence-views-report-20261130/.
