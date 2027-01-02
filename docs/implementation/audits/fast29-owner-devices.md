# REQ-SEC-061 · Проверка монтирования в госте KVM

База 93502b91bd7ed27f087cf906b7ee066407e6cf79. Существующий сценарий с имитацией D-Bus проверяет сообщения. Отдельный режим --devices проверяет связку hics-fm-storage, udev, UDisks2, polkit и ядра гостя. Скрипты внутри образа по отдельности не запускать.

Сборщик создаёт второй обычный файл ext4 с меткой HICS_TEST, фиксированным UUID и контрольным содержимым. QEMU получает его как virtio только для чтения. Сети, проброса устройств хранения хоста и общих каталогов нет. Только в образе правило udev помечает тестовый vdb как несистемный. Клиент проверяет маркер ядра, QEMU, UID 2101, режим чтения и идентичность устройства по данным текущего запуска. Использует публичную execute и строку из list. Правило гостевого polkit разрешает монтирование только для caller и /dev/vdb на этапе allow. Сценарий проверяет авторизацию с заданной политикой гостя. Политику дистрибутива и ввод пароля он не проверяет.

## Локальные проверки

- python3 -B scripts/ownership-guest/test_devices_verify.py прошёл два теста анализатора с 11 отрицательными случаями на синтетических данных.
- python3 -B scripts/test-owner-boundary.py прошёл на 749 исходниках.
- bash -n отдельно для scripts/test-ownership-guest.sh и scripts/ownership-guest/{devices,device-decision}, node --check <scripts/ownership-guest/device.rules, rustfmt --edition 2024 --check crates/hics-fm-storage/examples/ownership_device.rs и git diff --cached --check прошли.
- Сборка клиента, GUI, KVM и полная приёмка здесь не запускались. Статус требования не менялся.

## Интегратору

Из hics-files одной ревизии под qa.lock и обычными лимитами из OWNERSHIP.md. Нужен свежий частный HICS_OWNERSHIP_BUILD с tmp, debug и native/native/ownership/{hics-fm-helper,ownership-guest-client} по тому же документу. Требуются существующие KVM, ядро с virtio-blk и ext4, QEMU, mkfs.ext4, systemd-udevd с kernel и varlink sockets, udisksd с D-Bus и polkit policy, libbd_*.so.3. Пакеты и права хоста не менять. Сохранить stdout, stderr и guest-devices.log.

```bash
set -euo pipefail
git rev-parse HEAD
base=${HICS_OWNERSHIP_BUILD:?}
unset OWNERSHIP_OUTPUT
export TMPDIR="$base/tmp" CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo build --locked --offline -j1 -p hics-fm-storage --example ownership_device
install -Dm755 "$CARGO_TARGET_DIR/debug/examples/ownership_device" "$base/debug/examples/ownership_device"
bash scripts/test-ownership-guest.sh --devices
```

Успех требует нулевого выхода сборщика, неизменного SHA-256 образа и совпадения журнала. Обязательны Denied без монтирования, затем открытие точного URI и чтение контрольных байтов, строка mountinfo с текущим номером vdb и ro, отключение, повторный Denied без монтирования. В журнале polkit нужны три запроса одного вида filesystem-mount или filesystem-mount-other-seat для того же пользователя и диска. Ошибка транспорта, пропуск, повтор, отсутствие зависимости или один финальный маркер приёмку не подтверждают.

## Повторное испытание на ext4

Восстановлен вариант 2185cea5 с сохранением режима --gui-cancel.
Для отдельного дискового каталога ext4 используется HICS_KVM_SCRATCH
с проверками владельца и режима 0700. Первый запуск остановился до
проверки UDisks2. В образ добавлена libblkid.so.1, импорт blkid и
сопоставление ID_FS_LABEL разделены на последовательные правила udev.
Один импорт библиотеки проблему не устранил.

devices4.log и ci-A7BqlMbt/guest-devices.log подтверждают все три
решения filesystem-mount-other-seat, чтение контрольного файла,
отключение и отсутствие монтирования после отзыва. Проверка образа
sha256sum и проверка журнала вернули 0. Изменения правил ограничены
гостевой системой. Это доказательство сценария устройств, не всей SEC-061.
