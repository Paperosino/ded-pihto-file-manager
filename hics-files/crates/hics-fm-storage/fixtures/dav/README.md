# REQ-NET-046 • ответы PROPFIND

Снимки ответов 207 от временных серверов на loopback. В каждом создан каталог docs с подкаталогом Notes и файлом «ёж & one.txt» из пяти байтов hello. Запрос с Depth 1 включал resourcetype, getetag, обе квоты DAV, oc:fileid и nc:has-preview. Последние два свойства добавлены для проверки разделения пространств имён. Приложение их не запрашивает и не использует. В ответах нет заголовков авторизации.

| Файл | Образ | Digest |
|---|---|---|
| apache.xml | httpd:2.4 с mod_dav_fs | 9cf7522cf82993ba13c53f0a81ff3b4fff5ae2a7e50daaa95421fbf13f8ec82f |
| owncloud.xml | owncloud/server:10.15 | 8bff31563f3f165b2d5d5b6377c4555e2ce6f4943c58c9e5f8ba19e53415823d |
| nextcloud.xml | nextcloud:31-apache | 07ec73cc816e58d6f45a162cd53ef886462c29271a23fc68d0124cec276e3767 |

Команда `cargo test --offline --locked -p hics-fm-storage --lib captured_multistatus_from_three_servers` прогоняет тела ответов через штатный парсер без сети. При повторной съёмке изменятся ETag, поэтому обновите ожидаемые значения в тесте. В Apache свойства DAV используют разные префиксы, а ETag слабый. В ownCloud и Nextcloud недоступное место обозначено отрицательным служебным значением. Проверяется отсутствие ложного нуля.
