if (qgetenv("CHECK_MODE").startsWith("usage")) {
  const bool scaled = qgetenv("CHECK_MODE") == "usage-scale";
  if (scaled)
    w->resize(1760, 1300);
  auto registry = w->findChild<QObject *>("actionRegistry");
  auto dialog = w->findChild<QObject *>("diskUsage");
  auto folder = w->findChild<QObject *>("folderModel");
  QVariant ok;
  require(dialog && folder && registry &&
              QMetaObject::invokeMethod(
                  registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                  Q_ARG(QVariant, QVariant("diskUsage"))) &&
              ok.toBool(),
          "usage command");
  auto page = [&] { return dialog->property("pageData").value<QJSValue>(); };
  auto row = [&](int i) { return page().property("rows").property(i); };
  const auto mode = qgetenv("CHECK_MODE");
  if (mode != "usage") {
    const bool pages = mode == "usage-pages";
    wait([&] { return page().property("total").toInt() == (pages ? 103 : 5); },
         "chart scan");
    frame();
    click("usageMode1");
    frame();
    auto chart = visibleItem(w->contentItem(), "usageChart");
    require(chart && chart->width() > 0 && chart->height() > 0, "ring area");
    auto aligned = [&] {
      for (int sort = 0; sort < 3; ++sort) {
        auto button = visibleItem(w->contentItem(), "usageSort" + QString::number(sort));
        require(button && button->width() + 1 >= button->implicitWidth() &&
                    button->mapToScene(QPointF(button->width(), 0)).x() <= w->width(),
                "sort label and arrow fit");
        if (scaled)
          require(button->property("font").value<QFont>().pixelSize() == 26,
                  "200 percent text");
      }
      for (int i = 0; i < 2; ++i) {
        auto value = visibleItem(w->contentItem(), "usageValue0_" + QString::number(i));
        auto header = visibleItem(w->contentItem(), "usageSort" + QString::number(1 - i));
        require(value && header && qAbs(value->mapToScene(value->boundingRect().center()).x() -
                                        header->mapToScene(header->boundingRect().center()).x()) <= 2,
                "numeric column centers match headings");
        require(value->property("font").value<QFont>().pixelSize() == (scaled ? 26 : 13),
                "numeric font follows interface scale");
      }
      auto name = visibleItem(w->contentItem(), "usageSort2");
      auto rows = visibleItem(w->contentItem(), "usageRows");
      require(name && rows && name->mapToScene(QPointF()).x() >=
                  rows->mapToScene(QPointF()).x() &&
                  qAbs(rows->mapToScene(QPointF()).x() -
                       chart->mapToScene(QPointF(chart->width(), 0)).x()) < 16,
              "header follows list beside chart");
    };
    aligned();
    auto parts = [&] { return chart->property("parts").value<QJSValue>(); };
    auto select = [&](double x, double y) {
      auto pos = chart->mapToScene(QPointF(chart->width() * x, chart->height() * y));
      QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, pos.toPoint());
      frame();
    };
    auto chosen = [&] {
      return dialog->property("selected").value<QJSValue>().property("name").toString();
    };
    if (pages) {
      auto *rowsView = visibleItem(w->contentItem(), "usageRows");
      require(rowsView, "visible usage rows");
      rowsView->forceActiveFocus();
      auto index = [&] { return rowsView->property("currentIndex").toInt(); };
      QTest::keyClick(w, Qt::Key_End);
      require(index() == 99, "last loaded row");
      QTest::keyClick(w, Qt::Key_PageUp);
      require(index() >= 0 && index() < 99, "page up");
      QTest::keyClick(w, Qt::Key_Home);
      require(index() == 0, "first loaded row");
      QTest::keyClick(w, Qt::Key_PageDown);
      require(index() > 0 && index() < 99, "page down");
      QTest::keyClick(w, Qt::Key_Home);
      auto checkRemainder = [&] {
        auto sections = parts();
        auto rest = sections.property(sections.property("length").toInt() - 1);
        double total = 0;
        auto rows = page().property("rows");
        for (int i = 0; i < rows.property("length").toInt(); ++i)
          total += rows.property(i).property("allocated").toString().toDouble();
        double share = total / page().property("allocated").toString().toDouble();
        require(rest.property("index").toInt() == -1 &&
                    qAbs(share + rest.property("weight").toNumber() - 1) < 1e-10,
                "other pages keep whole-folder denominator");
      };
      checkRemainder();
      for (int target : {100, 0, 100}) {
        QTest::keyClick(w, target ? Qt::Key_PageDown : Qt::Key_PageUp, Qt::AltModifier);
        wait([&] { return dialog->property("offset").toInt() == target; }, "usage paging");
      }
      click("usageMode2");
      frame();
      checkRemainder();
      auto before = chosen();
      select(0.9, 0.9);
      require(chosen() == before, "neutral region does not select a file");
    } else {
      require(parts().property("length").toInt() == 3 &&
                  parts().property(0).property("weight").toNumber() == 0.5,
              "half circle and two quarters");
      select(0.24, 0.5 + 0.26 * chart->width() / chart->height());
      require(chosen() == "alpha", "ring select second");
      select(0.5, 0.5);
      require(chosen() == "alpha", "ring center ignored");
      require(w->grabWindow().save("/work/ring.png"), "ring frame");
      click("usageMode2");
      frame();
      require(chosen() == "alpha", "retain selection across modes");
      select(0.8, 0.8);
      require(chosen() == "beta", "treemap select third");
      require(w->grabWindow().save("/work/map.png"), "map frame");
      w->resize(scaled ? 1280 : 640, scaled ? 960 : 480);
      frame();
      aligned();
      require(w->grabWindow().save("/work/small.png"), "small map");
      click("usageMode0");
      frame();
      require(chosen() == "beta" && !chart->isVisible(), "table restore");
      click("usageMode2");
      frame();
      for (int column : {1, 2, 0}) {
        click("usageSort" + QString::number(column));
        frame();
        aligned();
      }
      click("usageMode0");
      frame();
      require(chosen() == "real" && !chart->isVisible(), "table restore");
    }
    click("usageClose");
    fprintf(stderr, "PASS compare usage visual modes %s\n", mode.constData());
    qApp->quit();
    return;
  }
  wait([&] { return page().property("total").toInt() == 3; }, "usage rows");
  frame();
  require(page().property("logical").toString() ==
                  QString::number((1 << 26) + 8192) &&
              page().property("allocated").toString() == "8192" &&
              page().property("missing").toInt() == 1,
          "unique data");
  auto item = [&](QString name) { return visibleItem(w->contentItem(), name); };
  auto bar = item("usageBar0");
  auto other = item("usageBar1");
  auto first = item("usageRow0");
  require(first && bar && other && bar->width() > 100 && other->width() == 0 &&
              item("usageWarning"),
          "chart and warning");
  auto accessible = QAccessible::queryAccessibleInterface(first);
  require(accessible && accessible->role() == QAccessible::ListItem &&
              accessible->text(QAccessible::Name).contains("real") &&
              accessible->text(QAccessible::Name).contains("На диске"),
          "accessible first row");
  require(w->grabWindow().save("/work/usage.png"), "usage frame");
  click("usageSort2");
  frame();
  require(row(0).property("name").toString() == "closed", "name ascending");
  click("usageSort2");
  frame();
  require(row(0).property("name").toString() == "real", "name descending");
  click("usageSort1");
  frame();
  require(row(0).property("name").toString() == "deep", "logical descending");
  click("usageEnter");
  frame();
  require(page().property("total").toInt() == 2 &&
              row(1).property("shared").toBool(),
          "nested shared");
  w->resize(640, 480);
  frame();
  require(w->grabWindow().save("/work/narrow.png"), "narrow usage");
  click("usageUp");
  frame();
  require(page().property("total").toInt() == 3, "parent");
  click("usageEnter");
  frame();
  QTest::keyClick(w, Qt::Key_Down);
  frame();
  require(dialog->property("selected")
                  .value<QJSValue>()
                  .property("name")
                  .toString() == "alias",
          "keyboard selection");
  QTest::keyClick(w, Qt::Key_Up);
  frame();
  click("usageReveal");
  wait(
      [&] {
        QString uris;
        return !dialog->property("visible").toBool() &&
               QMetaObject::invokeMethod(folder, "selectedUrisJson",
                                         Q_RETURN_ARG(QString, uris)) &&
               QJsonDocument::fromJson(uris.toUtf8()).array() ==
                   QJsonArray{"file:///work/home/deep/sparse"};
      },
      "reveal selected sparse file");
  fprintf(stderr, "PASS compare usage chart totals sort accessible hardlink "
                  "sparse incomplete subtree reveal\n");
  qApp->quit();
  return;
}
