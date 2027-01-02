# REQ-KBD-001 · §13 №71 · автономная сборка QMLTermWidget

База f985e1f7. Источник — уже проверенный локальный полный репозиторий
Swordfish90/qmltermwidget с объектом коммита
`8913504fa2ebd220ebe7c680c32954e1b3c035c5`. Требуется самодостаточный
Git-каталог без внешних alternates. Рабочие файлы, ветка и HEAD не участвуют.
Два отдельных запуска bwrap --unshare-all исключают сеть. Первый читает
Git-каталог и выдаёт git archive --format=tar с tar.umask=0002. До распаковки
проверяется SHA-256 `40a1a032a245808588cee6f32f1891a9a3ece7fc1b657fdeb45eda55fa1a5d4b`.
При ином формате архива проверка остановится. Контрольная сумма привязана
к проверенному локальному снимку, подпись издателя скрипт не проверяет.

Второй запуск видит /usr и /src только для чтения. Для /build, /home и /tmp
используются отдельные подкаталоги нового каталога на диске. Требуются
Bash, Git, GNU tar, coreutils, diffutils, findutils, findmnt, bubblewrap,
g++, GNU make, qmake6 и заголовки Qt 6 Quick, QML, Widgets и OpenGL.
Эталонный Makefile собран с Qt 6.12.1. Запускать под qa.lock из hics-files.
Задать APP абсолютным путём к проверяемому бинарнику. OUT и каталог пробы
должны отсутствовать до запуска.

```bash
D=/var/tmp/dpfm/integrate-b4a0255c
OUT="$D/terminal-offline-01"
bash qa/keyboard/build-terminal-module.sh "$D/qmlterm-ref" --verify-source
bash qa/keyboard/build-terminal-module.sh "$D/qmlterm-ref" "$OUT"
(cd "$OUT" && sha256sum --check --quiet module.sha256)
bash qa/keyboard/terminal-panel.sh "$APP" "$D/panel-offline-01" panel "$OUT"
```

qmake6 /src/qmltermwidget.pro и make -j1 выполняются без установки.
build.log содержит версии и вывод сборки. После сверки qmldir, QML,
цветовых схем и раскладок готовый модуль перемещается из build в
OUT/QMLTermWidget. Результат включает revision, source.tar и module.sha256.
Никакие бинарники не добавляются в Git. Совпадение бинарных хешей на разных
компиляторах не гарантируется. Если сборка прервалась, для нового запуска
выбрать другой путь. Существующие каталоги скрипт не перезаписывает.

В этой ветке прошли bash -n, --verify-source в bwrap, сравнение ресурсов
qmlterm-ref и term-out через cmp и diff -qr, отказ при существующем term-out
и отказ для постороннего Git-каталога. Компиляция и GUI оставлены интегратору.
