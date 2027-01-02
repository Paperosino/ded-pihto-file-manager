# Внешний буфер и границы галереи — 30.11.2026

Промежуточная приёмка: 56 met / 265 partial / 1557 unassessed из 1878. Статусы
не повышались. Этот проход расширяет доказательства, не завершает спецификацию.

## Clipboard и PRIMARY

`native-filename-clipboard-smoke.py --backend labwc --adversarial --mode all`:
12 случаев PASS — четыре прежних positive и восемь pending-foreign-read.
Источник — отдельный stock Qt процесс без HICS extension. Consumer использует
настоящие FilenamePastePolicy/Reader и проверенный private Qt v2 runtime.

Остановка только своего producer подтверждена SIGCHLD + bounded sigtimedwait +
waitpid(WUNTRACED), без sleep. Пока producer остановлен, consumer отвечает на
observe: busy, исходные text/cursor/range/Undo и native focus проверены. Для обоих
режимов проверены resume, реальный timeout, invalidate и смена foreign owner на
локальную immutable publication без смены фокуса. При отказе draft/selection/Undo
сохранены; поздний ответ после SIGCONT не применяется. После каждого отказа
успешны отличающиеся local и новые foreign публикации с точным текстом и Undo.
Stopped children возобновляются в finally до штатного завершения.

Граница: admission/observe не доказывают, что отмена попала именно после
receiveOffer. Это проверка pending foreign acquisition и отзывчивости компонента
на команды, не actual-app paste gesture, hardware input, IME/AT, foreign-to-foreign
replacement или XWayland peer. Штатная упаковка private v2/minimum Qt 6.9 открыта.

## Галерея

Добавлены --gallery-anchor right-edge / partial-card: короткое a.txt на девятой
карточке, контролируемое горизонтальное положение перед F2. Проверяются baseline
видимого имени до F2, реальные slot/ancestor clips, поле и центр действий с clamp,
прокрутка до скрытия, refresh, возврат, Escape и независимый raw namespace/inode/
payload/journal oracle. Это контролируемые Qt window events и geometry setup,
не естественное воспроизведение пользовательского смещения и не hardware wheel.

Четыре случая PASS: en wide/normal motion и ru narrow/reduced × right/partial.
Дополнительно три обычных cancel regression Icons/Columns/Gallery PASS. Повтор
ru narrow partial после общих gates PASS, кадры просмотрены глазами. В этих
состояниях боковое смещение действий не подтверждено. Не проверены все масштабы,
крупный текст, RTL и исходное неизвестное состояние пользователя.

Два сбоя первых fixtures не признаны дефектами продукта:

- choose → syncPreview → Contain нормализует частично скрытую карточку; теперь
  частичное положение задаётся после выбора и ожидается новый frame;
- возвратный wheel, рассчитанный на row 0, перескакивал nonfirst source к X=0
  и ждал невозможного anchoring. Новый сценарий использует меньшие window wheel
  события и останавливается по реальному anchoring после хотя бы одного жеста.

## Gates и evidence

App SHA256: 198ef4faaab0afa0a34683a3840ea97db53468a4988c4929564706574e5434b4.
Свежая app build, 778 libtest ok, fmt, strict Clippy, requirements/translations/
motion/contrast/symbols и diff check PASS. Пять SKIPPED helper messages остаются
ограничением (включая self-test счётчика); libtest ignored=0 не доказывает
условные full/near-full FS, trashless и absent-btime ветви. Helper tests 7 и
private runtime tests 12 PASS. После gates также PASS actual-app pending-pointer
newline insertion с независимым precommit oracle.

Архив результатов, логов, просмотренных кадров, fixture snapshot и SHA manifest:
`/var/tmp/dpfm/evidence-native-anchor-20261130/`. Общий Cargo cache и проверенные
Qt/compositor toolchains сохраняются для дальнейшей native приёмки.
