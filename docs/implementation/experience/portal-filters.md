# E01 · Группы фильтров FileChooser

Реализация 27cb39a281ca7c7b592e7bbea0c7ef74eae25de3. Контракт сверялся по локальным XML org.freedesktop.portal.FileChooser и org.freedesktop.impl.portal.FileChooser. Стенд с временной шиной, Desktop, Documents, отдельным Flatpak org.example.PortalClient и Qt offscreen software. Два прохода, мышью и с клавиатуры, по семь запросов.

1. OpenFile открывается с запрошенной второй группой JPEG. Переход на PNG показывает файлы image/png и сохраняет доступ к каталогу. Подтверждена выдача photo.png с сигнатурой PNG.
2. Следующий вызов выбрал photo.jpg по регистрозависимой маске с классами символов. Проверены имя, сигнатура и путь в Documents.
3. В обоих ответах клиент через g_variant_equal проверил точное значение current_filter, включая порядок правил. Отвергнуты неизвестный вид правила, некорректный MIME и группа вне списка.
4. SaveFile переключён с JPEG на Text. Проверены согласие на замену, полученная группа text/plain и запись клиентом в response.txt с проверкой на хосте.
5. Одиночный current_filter Mixed объединил image/* и other.txt. После выбора denied.png и Escape ответ 1 без URI и фильтра. В каталоге выданных документов клиента файл отсутствовал.

Журнал /mnt/SSD200/recovery.lKF5Eb2k/eng6917.log. SHA256 debug 5f9e795e8a9e286bc494441114f481d66278d0093ade8b7cb63b8162303dbfb9. Просмотрены png.png, jpeg.png, cancel.png, save.png в e1-6917-key. Пройдены также выбор каталога, множественный выбор, Close, смена владельца и отказ прямому отправителю. В изолированной сессии есть предупреждения сторонних служб о недоступности шины и отсутствии обработчиков камеры и геолокации. Реальная пользовательская конфигурация порталов не менялась. Границы и лимиты описаны в FILE_ACTIONS.md.

~~~bash
python3 -B qa/portal/provider-contract.py "$APP" "$OUT/contract"
bash qa/portal/provider.sh "$APP" "$OUT/mouse"
bash qa/portal/provider.sh "$APP" "$OUT/key" --keyboard
~~~
