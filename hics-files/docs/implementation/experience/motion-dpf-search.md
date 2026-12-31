# HM-DPF-005 · Поиск

База ffcb977cbfe8616fc99beb3bdad0fa9596616ff8, реализация 05d027600de3525a37539aa3e6a6ea4a340ab972.
Сборка 6188 cargo build --offline --locked -p hics-fm-app в профиле dev,
проверено совпадение 924 входов. SHA-256 приложения
0bbd01507ebbe15f2801bf00041171ebc9e67c211d6ac5d0a425107c63aaed4a.

## Доставка результата

SearchDialog использует два MotionValue профиля Compact на общем MotionHost окна.
Фильтры следуют открытию поиска, список следит за непустым запросом и строками.
Состояние диалога не зависит от завершения анимации. Существующий restart отменяет
токен и сбрасывает страницы. В index_search.rs замыкание очереди проверяет токен
непосредственно перед публикацией. Отдельная отмена в библиотеке не нужна.

## Приёмка

bash qa/keyboard/preview.sh APP OUT search-motion в bubblewrap, offscreen/software.
В 6189 осмотрены filters.png и results.png. В 6190 пройдена усиленная проба.

1. Ctrl+Shift+F оставляет фокус в строке, видны фильтры. На afterAnimating
зафиксировано промежуточное значение канала фильтров.
2. Запрос needle вернул ровно одну строку file:///work/home/child/needle.
Зафиксированы промежуточное и конечное значения канала выдачи.
3. Фильтр событий перехватывает MetaCall занятой модели перед доставкой.
Ctrl+A и Backspace очищают запрос. Во втором случае добавлен Escape.
Исходное сообщение передаётся модели. Число строк не меняется, снимок пуст,
повторного opened нет, цель движения результатов нулевая. Новое открытие
с пустой выдачей и новый успешный запрос исключают постоянную блокировку.

Маркер PASS search motion filters results clear queued close reopen добавлен в
keyboard-extended. В 6190 прошли search.sh (indexed, fallback, saved, portable),
extended empty, 74 проверки приёмки и check-motion по 68 QML.
Старые сценарии pages и range не учитывали остановку Tab на resetFilter из
23f8cf8e. Добавлена проверка этой остановки, включая обратный ход в pages.
В 6191 прошли search-pages.sh (1000+1, клавиатура и мышь), search-extended.sh
range и content. Полный extended и физический Wayland не проверялись.
