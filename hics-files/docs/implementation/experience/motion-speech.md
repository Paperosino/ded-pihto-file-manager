# HM-INP-005. Озвучивание действий

База 4c8c1adaaff905d04198f1e5118ade771dfa2974. Изменения f709a340744c1b41f6e70b1b73b3d085f3c738f2.
MotionLab --nested, Qt 6.12.1, Orca 51.2-1, отдельные labwc и D-Bus.
Из hics-files под qa.lock выполняется bash qa/experience/motion-speech.sh
с путём к MotionLab и новым каталогом. SHA-256 установленной копии
cdc92d874a2a3a281bd2f858652bc315a53191ea27809f6ce4c6dc01282ab98f.

1. В исходном дереве были одновременно видны имена кнопок всех уровней,
   у поля заметки отсутствовало имя. После исправления QAccessible видит
   Open preview на первом уровне, Close preview, Your preview note и
   Show details на втором, Back to preview на третьем. Каждое имя один раз.
2. Во время обоих переходов есть дочерние элементы визуального слоя.
   Ни он, ни его потомки не встречаются при обходе дерева доступности.
3. Orca передала на синтез ровно по одной фразе Open preview button,
   Your preview note text, Show details button, Back to preview button.
   Проверен весь поток до выхода с учётом служебных сообщений и заголовка.
   Дублирование Show details button в журнале отвергнуто.

Прогоны ms-6057 и ms-6059, app.log и speech.jsonl. Методы press и setFocus
вызваны через QAccessibleActionInterface. Первоначальный синтетический
пробел в этой сессии не перевёл фокус. Причина не установлена. Физический
ввод и звук не проверялись. Записан SSML через qa/a11y/fake_speechd.
В изолированной шине были сообщения об отсутствии systemd1 и поддержке
GetApplicationBusAddress. Доставка речи подтверждена обоими прогонами.
Отдельно eng6058.log, Release Qt 6.9.0 и 6.12.1 по 70/70 CTest,
включая клавиатурный MotionQuick.nested, строгий qmllint прошёл.
