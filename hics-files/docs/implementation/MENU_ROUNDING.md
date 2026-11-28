# Скруглённый фон контекстных меню

У `HicsMenu` фон был авторским SDF-блобом с закруглённой рамкой. Однако software
fallback `BlobShape` рисовал `QSGSimpleRectNode`, то есть сплошной прямоугольник.
Закруглённая рамка поверх него не обрезала углы заливки.

Общий компонент меню теперь использует SDF при подтверждённой доступности шейдера,
а иначе — штатный `Rectangle` с тем же цветом и `Theme.blobLargeRadius`.
Неподтверждённый renderer не считается поддерживающим SDF: первый кадр также имеет
правильный fallback. Отступы удерживают фон выделенного пункта внутри внешнего
закругления. Ширина меню измеряется по пунктам и ограничивается шириной overlay,
а не шириной кнопки, из которой меню открыли.

## Проверка

`TREE_COPY` сохраняет кадр до открытия и кадр открытого меню. По реальной геометрии
`background.mapRectToScene()` проверяются 12 точек в четырёх углах. Внутренняя
поверхность должна отличаться от кадра под ней, а углы должны сохранять подложку
с допуском только на мягкую тень. Полностью прозрачное меню проверку не проходит.

```sh
HICS_FM_SMOKE_TREEREAL=1 HICS_FM_SMOKE_TREE_COPY=1 python3 scripts/gui-smoke.py --output /tmp/menu.png
HICS_FM_SMOKE_TREEREAL=1 HICS_FM_SMOKE_TREE_COPY=1 HICS_FM_SMOKE_GPU=1 python3 scripts/gui-smoke.py --output /tmp/menu-opengl.png
HICS_FM_SMOKE_TREEREAL=1 HICS_FM_SMOKE_TREE_COPY=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_UI_LANGUAGE=ru HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --output /tmp/menu-narrow.png
```

`HICS_FM_SMOKE_GPU=1` использует offscreen OpenGL, отдельно от software; это не
проверка нативной Wayland-сессии или производительности физического GPU.

Отрицательная фикстура `HICS_FM_SMOKE_MENU_SQUARE=1` меняет радиус только тестового
fallback на ноль перед снимком. Ожидается отказ с кодом приложения 791 — эта
фикстура не считается успешным обычным GUI-прогоном. В первом проверенном кадре
обычный фон дал interior delta 24 и corner delta 0; квадратная фикстура — 24 и 24,
что правильно вызвало отказ. Проверка тем самым различает исходный дефект.
