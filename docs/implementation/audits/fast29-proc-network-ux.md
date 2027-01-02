# REQ-UX-003 · условие 16 · подключение к серверу

База aa5e1298. В StorageDialog.qml добавлены идентификатор serverStatus и
индикатор serverProgress в строке состояния. При reduced motion остаётся
текст. Кнопка serverConnect меняется с Connect на Cancel по service.busy.
Кнопка вызывает StorageModel::cancel, закрытие диалога вызывает leave и
cancel. В crates/hics-fm-qt/src/storage.rs busy выставляется до запуска
работника. Доставка результата remote_task проверяет токен отмены.

| Путь в StorageDialog.qml | Общие контролы | Граница доказательства |
| --- | --- | --- |
| connectServer → service.login → remote_task(Task::Login) для davs, sftp, smb, s3, ftp, ftps при useNative | serverConnect и serverStatus с Connecting… до появления listing | Реальная проба ниже только для davs с анонимным доступом. Остальные перечислены по коду nativeScheme. |
| connectServer → service.request("connect", …) при системном режиме или другом допустимом адресе | Та же кнопка и Waiting for the system… до mountChallenge | Нужен отдельный замер системного подключения. Запрос пароля имеет собственное состояние. |
| Опубликованный listing, включая предварительный, или showNfs | Строка serverStatus скрыта. В списке используется remoteLeave. | Не переносить замер на передачу, просмотр, MTP, NFS, отдельный поиск или авторизацию. |

## Команды интегратору

Из hics-files под имеющейся блокировкой QA. Нужен APP с QML этой ревизии,
g++, Qt6Quick, Qt6Test, pkg-config, bwrap с пользовательскими пространствами
имён, Python 3, OpenSSL, en_US.UTF-8. Используется изолированная сеть и
локальный TLS. Новые стадии для регистрации предложены как
script:network-connect-button и script:network-connect-escape.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp
out=$(mktemp -d "$TMPDIR/ux003-network.XXXXXXXX")
echo "$out"
git rev-parse HEAD
sha256sum "${APP:?}"
for mode in button escape download; do
    bash qa/keyboard/retry-network.sh "$APP" "$out/$mode" "$mode" 2>&1 | tee "$out/$mode.log"
done
```

Каждая стадия требует код 0 и свою единственную итоговую строку.

* button — `PASS UX003 network davs button disconnected retry`
* escape — `PASS UX003 network davs escape late-attempt retry`
* download — `PASS keyboard DAV interrupted download waiting and manual retry` (регрессия прежней клавиатурной пробы, без зачёта времени)

Для первых двух стадий обязательны две строки
`UX003 davs ACTION ready_ns=N frame_ns=M`. Сначала ACTION совпадает с
режимом, затем retry. Каждый раз 0 < N ≤ M ≤ 200000000. Общий
qa/cancel-routes/progress_frame.h запускает часы перед Space, проверяет
статус и доступную кнопку Cancel в окне на afterAnimating и берёт следующий
frameSwapped. Снимок PNG делается позже и не служит таймером. Оба PROPFIND
удерживаются дольше 200 мс по часам сервера.

В button сервер требует EOF либо сброс TLS до повтора. В escape проверяется
закрытие диалога и возврат фокуса, затем повторное открытие и подключение.
Первый ответ со stale.txt сервер пытается отправить при уже занятой второй
операции. Закрытое соединение допустимо, доставка старого ответа клиенту не
гарантируется. До разрешения второго ответа запрещены публикация remote,
предварительные строки и ошибка. Затем требуется одно уведомление remote,
одна строка remote.txt в модели и такой же видимый делегат. Сохранить
profile/{app.log,trace.log} и PNG режима, retry.png и listed.png, проверить
их визуально. Первый отказ сохранять. Пропуски не засчитывать.

Локально прошли g++ -std=c++20 -Wall -Wextra -Wformat-security -Werror
-fsyntax-only -fPIC qa/keyboard/retry-network.cpp с флагами pkg-config
--cflags Qt6Quick Qt6Test, bash -n qa/keyboard/retry-network.sh,
git diff --check и синтетические проверки Python для обоих режимов.
Проверены граница 200000000 нс, превышение на 1 нс, перепутанные времена,
пропущенная и дублированная строки, неполная трасса и ошибка QML.
Запусков GUI и замеров приложения здесь не было. Условие 16 остаётся открытым.
