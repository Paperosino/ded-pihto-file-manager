const auto mode = qgetenv("FOOTER_MODE");
if (mode == "sizes" || mode == "empty") {
  w->resize(1024, 600);
  auto amount = item("statusSelectionSize"), free = item("statusFreeSpace");
  auto text = [](QQuickItem *i) {
    return i->property("text").toString().simplified();
  };
  const int total = mode == "sizes" ? 3 : 0;
  auto verify = [&](QString tag, int selected, QString size) {
    QString summary =
        selected ? QString("Выделено: %1 из %2").arg(selected).arg(total)
                 : QString("Объектов: %1").arg(total);
    bool ok = QTest::qWaitFor(
        [&] {
          return v->property("count").toInt() == total &&
                 text(label) == summary && text(amount) == size &&
                 amount->isVisible() == !size.isEmpty() && free->isVisible() &&
                 !text(free).isEmpty();
        },
        4000);
    frame();
    fprintf(stderr, "%s: %s | %s | %s\n", qPrintable(tag),
            qPrintable(text(label)), qPrintable(text(amount)),
            qPrintable(text(free)));
    check(w->grabWindow().save("/work/" + tag + ".png"), "size frame");
    check(ok, qPrintable(tag));
    if (selected)
      check(rect(bar).contains(rect(amount)) &&
                !rect(clear).intersects(rect(amount)) &&
                !rect(amount).intersects(rect(free)),
            "amount bounds");
  };
  verify("unselected", 0, "");
  if (total) {
    auto select = [&](QString name,
                      Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
      auto content = v->property("contentItem").value<QQuickItem *>();
      for (auto row : content->childItems()) {
        if (row->isVisible() && row->property("name").toString() ==
                                    QChar(0x2068) + name + QChar(0x2069)) {
          QTest::mouseClick(w, Qt::LeftButton, modifiers,
                            rect(row).center().toPoint());
          frame();
          return;
        }
      }
      check(false, qPrintable(name));
    };
    select("zero");
    verify("zero", 1, "Размер выбранного: 0 Б");
    select("folder");
    verify("unknown", 1, "Размер неизвестен");
    select("four", Qt::ControlModifier);
    verify("partial", 2, "Частично: 4 Б");
    click(item("statusDetailsToggle"));
    check(text(item("statusDetails")).contains("Частично: 4 Б"),
          "expanded partial");
    click(item("statusDetailsToggle"));
    click(clear);
    verify("cleared", 0, "");
  }
  fprintf(stderr, "PASS footer %s\n", mode.constData());
  qApp->quit();
  return;
}
