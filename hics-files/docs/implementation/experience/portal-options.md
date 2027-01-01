# E03 · FileChooser · 809fd3186390f9312c68dbdfd75c7309a8e24325

Проверена отладочная сборка hics-fm-app SHA256
`a0a5713e8d65b716bbbdbc9f2bf5f506daad072dc1b0a11940776bd4e4a3ec04`.
Изолированные шины Desktop и Documents, клиент Flatpak, для привязки окон два виртуальных выхода labwc по [E02](portal-parent.md).

1. choices — клиент получил изменённые кодировку и флажок и доступ к выбранному request #1.txt.
2. SaveFiles — после явного согласия на замену сохранён порядок z #1.txt и a.txt. Содержимое обоих файлов сверено на хосте. Небезопасные имена отклонены.
3. Выбор нескольких каталогов — выданы Shared и Second. Клиент прочитал разные child.txt через оба разрешения.
4. Два приложения — First отменён с кодом 1 без URI, Second получил только Second с кодом 0. Семь привязок Wayland и отзыв прошли. Проверены немедленный Close, чужой отправитель, повтор пути, восемь ожидающих, отказ при переполнении, отмена в обратном порядке и смена владельца.

Воспроизведение из hics-files с отдельным новым OUT и абсолютным APP

```bash
bash qa/portal/parent.sh "$APP" "$OUT/wayland"
python3 -B qa/portal/provider-contract.py "$APP" "$OUT/contract"
bash qa/portal/provider.sh "$APP" "$OUT/mouse"
bash qa/portal/provider.sh "$APP" "$OUT/key" --keyboard
```

10 из 10 сценариев каждым способом ввода. Проверены кадры choices, folders, batch, First и Second. Контракт прошёл в общем запуске и ещё три раза без задержки перед Close. Локальные журналы в /mnt/SSD200/recovery.lKF5Eb2k/eng6932.log и eng6933.log, кадры в e1-6932-key и e2-6932. Физические мониторы и все сторонние клиенты этим прогоном не проверялись.
