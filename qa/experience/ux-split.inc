if (qgetenv("FOOTER_MODE").startsWith("ux-split")) {
  w->resize(760, 520);
  frame();
  auto *left = item("folderView");
  auto *places = item("placesDivider");
  check(places->isVisible(), "initial sidebar");
  const auto placesWidth = places->x();
  check(QMetaObject::invokeMethod(w, "toggleSplit"), "split");
  check(QTest::qWaitFor([&] {
          auto *model = w->findChild<QObject *>("folderModelSecondary");
          return model && !model->property("busy").toBool() &&
                 !model->property("location").toString().isEmpty();
        }),
        "second pane");
  auto *right = item("folderViewSecondary");
  auto open = [&](const char *id, QString name) {
    auto *model = w->findChild<QObject *>(id);
    const auto path = QString("/work/home/Long project name 2026/") + name;
    bool accepted = false;
    check(model &&
              QMetaObject::invokeMethod(model, "openDirectory",
                                        Q_RETURN_ARG(bool, accepted),
                                        Q_ARG(QString, path)) &&
              accepted,
          "navigate");
    check(QTest::qWaitFor([&] {
            return !model->property("busy").toBool() &&
                   model->property("location") == path &&
                   model->property("count").toInt() == 1;
          }),
          "loaded");
  };
  open("folderModel", "Incoming");
  open("folderModelSecondary", "Archive");
  frame();
  check(w->grabWindow().save("/work/split.png"), "capture");
  for (auto *pane : {left, right})
    qInfo() << pane->objectName() << pane->width()
            << pane->property("detailsContentWidth");
  check(!places->isVisible(), "sidebar collapsed");
  auto child = [&](QQuickItem *pane, const char *name) {
    auto *result = pane->findChild<QQuickItem *>(name);
    check(result, name);
    return result;
  };
  auto verify = [&](QQuickItem *pane) {
    auto *path = child(pane, "panePath");
    auto shown = path->property("text").toString();
    for (auto isolate : {0x2066, 0x2067, 0x2068, 0x2069})
      shown.remove(QChar(isolate));
    check(path->isVisible() &&
              shown == QString("/work/home/Long project name 2026/") +
                           (pane == left ? "Incoming" : "Archive"),
          "local path");
    check(pane->property("detailsContentWidth").toDouble() <= pane->width() + 1,
          "no implicit scrolling");
    auto *heading = child(pane, "listHeaderHost");
    if (!heading->isVisible()) {
      auto *viewport = child(pane, "listViewport");
      auto *content = viewport->property("contentItem").value<QQuickItem *>();
      bool readable = false;
      for (auto *row : content->childItems()) {
        auto *name = row->findChild<QQuickItem *>("rowNameSlot");
        if (name && name->isVisible() && name->width() >= 120 &&
            rect(viewport).contains(rect(name).center()))
          readable = true;
      }
      check(heading->height() == 0 && readable &&
                pane->property("sizeColumnWidth").toInt() == 0 &&
                pane->property("modifiedColumnWidth").toInt() == 0 &&
                pane->property("typeColumnWidth").toInt() == 0,
            "name only with visible file");
      return;
    }
    bool hidden = false;
    for (auto id : {"headerNameSlot", "headerSizeSlot", "headerModifiedSlot",
                    "headerTypeSlot"}) {
      auto *slot = child(pane, id);
      if (!slot->isVisible()) {
        check(slot->width() == 0 && slot != child(pane, "headerNameSlot"),
              "hidden column");
        hidden = true;
      } else {
        check(!hidden && rect(slot).left() >= rect(pane).left() - 1 &&
                  rect(slot).right() <= rect(pane).right() + 1,
              "whole header");
      }
    }
  };
  verify(left);
  verify(right);
  check(QMetaObject::invokeMethod(left, "focusContent"), "focus left");
  frame();
  QTest::keyClick(w, Qt::Key_F6);
  frame();
  check(right->property("paneActive").toBool() &&
            !left->property("paneActive").toBool(),
        "keyboard pane switch");
  auto *divider = item("panelDivider");
  auto start = rect(divider).center().toPoint();
  auto before = left->width();
  QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
  QTest::mouseMove(w, start + QPoint(75, 0));
  QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, start + QPoint(75, 0));
  frame();
  check(left->width() > before + 30, "divider drag");
  verify(left);
  verify(right);
  click(child(right, "fullSplitTable"));
  frame();
  check(child(right, "headerTypeSlot")->isVisible() &&
            right->property("detailsContentWidth").toDouble() > right->width(),
        "explicit scrolling");
  click(child(right, "fullSplitTable"));
  QTest::mouseDClick(w, Qt::LeftButton, Qt::NoModifier,
                     rect(divider).center().toPoint());
  frame();
  check(divider->property("percent").toInt() == 50, "balanced panels");
  w->resize(1920, 900);
  frame();
  verify(left);
  verify(right);
  check(places->isVisible() && child(right, "headerTypeSlot")->isVisible(),
        "wide layout");
  w->resize(760, 520);
  frame();
  verify(left);
  verify(right);
  auto *area = child(right, "fileDropTarget");
  auto pos = rect(area).center().toPoint();
  const QString base = "/work/home/Long project name 2026/";
  const QString file = "Отчёт-январь-2026-Incoming.pdf";
  QMimeData mime;
  mime.setUrls({QUrl::fromLocalFile(base + "Incoming/" + file)});
  QDragEnterEvent enter(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                        Qt::ControlModifier);
  QCoreApplication::sendEvent(w, &enter);
  QDragMoveEvent move(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                      Qt::ControlModifier);
  QCoreApplication::sendEvent(w, &move);
  check(QTest::qWaitFor([&] {
          return !area->property("pending").toBool() &&
                 area->property("mode") == "copy" &&
                 area->property("destination").toString().endsWith("/Archive");
        }),
        "drop destination");
  frame();
  check(w->grabWindow().save("/work/drop.png"), "capture destination");
  auto *badge = child(right, "dropEffectBadge");
  check(badge->isVisible(), "destination badge visible");
  bool direction = false;
  for (auto *label : badge->childItems()) {
    auto text = label->property("text").toString();
    for (auto isolate : {0x2066, 0x2067, 0x2068, 0x2069})
      text.remove(QChar(isolate));
    direction |= text.contains("→") && text.contains(base + "Archive") &&
                 !text.contains("file://");
  }
  check(direction, "destination and direction");
  QDropEvent drop(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                  Qt::ControlModifier);
  QCoreApplication::sendEvent(w, &drop);
  check(drop.isAccepted() && QTest::qWaitFor([&] {
          QFile copy(base + "Archive/" + file);
          return copy.open(QIODevice::ReadOnly) && copy.readAll() == "data" &&
                 QFile::exists(base + "Incoming/" + file);
        }),
        "copy across panes");
  auto *job = w->findChild<QObject *>("copyJob");
  check(job && QTest::qWaitFor([&] { return !job->property("busy").toBool(); }),
        "copy finished");
  if (item("copyCancel")->isVisible())
    click(item("copyCancel"));
  check(QTest::qWaitFor([&] { return !item("copyCancel")->isVisible(); }),
        "copy dialog closed");
  frame();
  check(QMetaObject::invokeMethod(w, "toggleSplit"), "unsplit");
  frame();
  check(places->isVisible() && places->x() == placesWidth, "sidebar restored");
  auto *model = w->findChild<QObject *>("folderModelSecondary");
  check(right->isVisible() && model &&
            QMetaObject::invokeMethod(model, "setFilter",
                                      Q_ARG(QString, QString("*Archive.pdf")),
                                      Q_ARG(int, 1), Q_ARG(bool, true)),
        "set filter");
  check(QTest::qWaitFor([&] { return model->property("count").toInt() == 1; }),
        "filtered");
  auto *header = child(right, "listHeaderHost");
  check(QMetaObject::invokeMethod(header, "setColumnWidth", Q_ARG(QVariant, 1),
                                  Q_ARG(QVariant, 132)),
        "set custom size");
  check(QMetaObject::invokeMethod(right, "focusContent"), "focus right");
  QTest::keyClick(w, Qt::Key_O, Qt::ControlModifier | Qt::AltModifier);
  check(QTest::qWaitFor(
            [&] { return w->findChild<QQuickItem *>("sidePreviewPanel"); }),
        "preview loaded");
  frame();
  check(item("sidePreviewPanel")->isVisible() &&
            child(right, "headerSizeSlot")->width() == 132,
        "inspector and custom size");
  check(QMetaObject::invokeMethod(w, "toggleSplit"), "split filtered");
  frame();
  verify(left);
  verify(right);
  check(!places->isVisible() && item("sidePreviewPanel")->isVisible() &&
            model->property("count").toInt() == 1,
        "preserve filter and preview");
  for (auto *pane : {left, right}) {
    auto *viewport = child(pane, "listViewport");
    check(viewport->height() >= 44 &&
              !rect(viewport).intersects(rect(item("sidePreviewPanel"))),
          "usable filtered viewport");
    auto *mimeLabel = child(pane, "dropMimeLabel");
    check(!mimeLabel->isVisible() ||
              rect(mimeLabel).top() >= rect(viewport).top() + 44,
          "first row clear");
  }
  check(w->grabWindow().save("/work/filtered.png"), "capture inspector");
  check(QMetaObject::invokeMethod(w, "toggleSplit"), "restore filtered");
  frame();
  check(right->isVisible() && places->isVisible() &&
            places->x() == placesWidth &&
            item("sidePreviewPanel")->isVisible() &&
            model->property("count").toInt() == 1 &&
            child(right, "headerSizeSlot")->width() == 132,
        "restore second cycle");
  fprintf(stderr, "PASS footer ux-split\n");
  qApp->quit();
  return;
}
