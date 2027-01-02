# HM-INP-011. Разделение жестов

База dcb418e2f4f2a51bb5fafff6b7d9613f93e893b6. Реализация 8ec7f81e2d9622ded7099aad41d0373f73584e60.
Linux Release, Qt 6.9.0 и 6.12.1. На каждом SDK прошли 74/74 CTest
и два повтора с установленным модулем. Обычный MotionDriver сохраняет
режим Raw. Проба motion/tests/gestures.cpp включает Horizontal внутри
вертикального Flickable, программную отрисовку и ввод через QTest.

    ctest -R 'MotionQuick.(gestures|drag|driver)$' -V
    QT_QPA_PLATFORM=xcb QT_QUICK_BACKEND=software ./MotionGestureTests /path/to/lib/qt6/qml --xcb-cancel

1. Половина startDragDistance дала одно нажатие, превышение по X одно
   перетаскивание. По Y contentY изменился с 0 до 90 без активации.
2. ungrabMouse завершил жест отменой ещё до отпускания.
3. Второе касание отменило первое до снятия обоих пальцев.
4. Отпускание в (460,120) за окном 420×320 привело только к отмене.
5. Escape завершил захват до отпускания кнопки.
6. Повторный takeSystemDrag отклонён. Оба SDK в offscreen вернули
   IgnoreAction до получения Escape. Поэтому дополнительно на XCB
   проверена доставка Escape внутри QDrag::exec с возвратом IgnoreAction.
   Отпускание не добавило действия, следующее нажатие сработало один раз.

Полная трасса BTBDBCBCBCBCBCBTBC одинакова на обоих SDK. B означает начало,
T нажатие, D завершение перетаскивания, C отмену. Внешний получатель
данных не требовался. Нативный Wayland DnD здесь не проверялся.
