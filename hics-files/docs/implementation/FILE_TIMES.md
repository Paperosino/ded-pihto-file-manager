# Время файлов

Срез REQ-I18N-011/014/015 (spec 21 §4.3). `Format` — общий Qt formatter:

- `relativeTimeText(decimalSeconds, now = 0)` принимает исходную signed decimal
  строку без преобразования через JavaScript Number; `0` в `now` означает текущие
  часы. Числовой `relativeTime` сохранён для C++.
- Qt переводит каждый instant в локальную временную зону отдельно; offsets
  timestamp и now передаются существующему Rust bucket отдельно. Это учитывает
  переход DST между датами. Порог `<60 минут` применяется до календарных суток,
  в том числе через полночь, как указано в таблице спецификации.
- `DayAndMonth` теперь получает собственный формат без года: порядок месяца/дня
  и разделители извлекаются из `QLocale::dateFormat(LongFormat)`, не фиксируются
  под русский. Полная дата/время/названия дней также форматируются Qt. Для
  необычного Qt long pattern без ровно двух полей дня/месяца остаётся безопасный
  fallback на полную короткую дату; все локали мира этим не объявлены проверенными.
- `exactTimeText(decimalSeconds, nanoseconds)` показывает локальную полную дату,
  время с секундами, точную ненулевую дробную часть (до 9 знаков) и UTC offset.
  Дробь не округляется до миллисекунд; epoch zero и отрицательные секунды допустимы.
  Неизвестные, синтаксически неверные, вышедшие за диапазон Qt значения и
  nanoseconds >= 1e9 возвращают пустую строку.

`UiRow` сохраняет наличие времени отдельно (`modifiedAvailable`), наносекунды
(`modifiedNsec`) и точную строку секунд (`modifiedText`). Старое числовое
`modified` сохранено для совместимости; использовать его знак как признак наличия
нельзя. Роли дополняются при append/insert и обновляются точечно при metadata patch,
без пересоздания модели или filesystem I/O.

В `FileDelegate` относительная подпись зависит от общего `Format.clockSeconds`.
Один single-shot Qt timer обновляет binding не реже чем через 30 секунд, затем
перезапускается при следующем чтении clock потребителем. При отсутствии чтений
остаётся максимум один завершающий tick. Возврат приложения в active дополнительно
уведомляет binding. Это ограниченный UI clock, не polling файлов/каталогов;
источник metadata и файловые watchers не менялись. Изменение часов/системной зоны
отражается при следующем tick или activation. Подсказка мышью и accessibility
описание содержат точное локальное время с дробью/offset.

## Проверки

`HICS_FM_SMOKE_FORMAT=1` расширен синтетическими timestamp fixtures:
40 threshold-adjacent timestamps × UTC/Europe-Moscow/Asia-Tokyo × ru/en
(проверка валидного вывода), epoch/negative/ns и invalid input, отсутствие года
и локализованный месяц в DayAndMonth, DST Europe/Berlin с разными offsets
(проверка конкретной подписи «вчера»), сохранение epoch/ns в model projection.
Это не natural filesystem reproduction и не полная golden matrix 40×3 из spec 22:
threshold-adjacent matrix проверяет непустой вывод, существующие Rust unit tests —
ветвление bucket. Полная системная/native timezone и timer-resume acceptance
остаются отдельными проверками.

Локально выполнены C++ syntax-only compile `format.cpp` с установленными Qt 6.12
и `qmlformat -n` для FileDelegate. Cargo/build/GUI regression выполняет основной
агент последовательно с другими изменениями; успех до его проверки не заявлен.
Установка и системные настройки не менялись.

Интегратор, 28.11.2026: workspace audit зарегистрировал 620 libtest PASS.
FORMAT GUI-проба в узком русском окне прошла Qt time/DST/epoch/nanosecond assertions,
обновление всех time roles без потери выбора и вывод Properties через настоящий QML.
Gallery с обновлёнными metadata roles также прошла pixel/navigation/Properties
регрессию. Синтетические смены QLocale внутри FORMAT не являются переключением
языка приложения во время работы. Проверка живого 30-секундного tick/resume и
полная нормативная golden matrix остаются открытыми.
