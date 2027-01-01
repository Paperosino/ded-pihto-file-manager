if (qgetenv("FOOTER_MODE") == "ux-path") {
  w->resize(1100, 760);
  frame();
  auto *model = w->findChild<QAbstractItemModel *>("folderModel");
  check(model && model->rowCount() == 1, "music fixture");
  QTest::keyClick(w, Qt::Key_Home);
  frame();
  QQmlExpression address(qmlContext(v), v,
      "Format.displayLocation('sftp://reader:password@example.org/path?token=private#secret')");
  auto rendered = address.evaluate().toString();
  check(!address.hasError() && rendered.contains("example.org") && rendered.contains("path") &&
        !rendered.contains("reader") && !rendered.contains("password") &&
        !rendered.contains("private") && !rendered.contains("secret"), "remote location privacy");
  bool readable = true;
  for (auto dialog : {"propertiesDialog", "quickView"}) {
    const bool quick = QString(dialog) == "quickView";
    QTest::keyClick(w, quick ? Qt::Key_Space : Qt::Key_Return,
                    quick ? Qt::NoModifier : Qt::AltModifier);
    auto *popup = w->findChild<QObject *>(dialog);
    check(popup && QTest::qWaitFor([&] { return popup->property("opened").toBool(); }), dialog);
    auto *content = popup->property("contentItem").value<QQuickItem *>();
    check(content, "popup content");
    if (quick) {
      auto *flight = popup->property("flight").value<QObject *>();
      check(flight && QTest::qWaitFor([&] { return !flight->property("running").toBool(); }), "settled preview");
    }
    auto findPath = [&](auto &&self, QQuickItem *i) -> QString {
      if (!i->isVisible()) return {};
      auto text = i->property("text").toString();
      text.remove(QChar(0x2066)).remove(QChar(0x2068)).remove(QChar(0x2069));
      if (text.contains("/work/home/")) return text;
      for (auto child : i->childItems()) {
        auto result = self(self, child);
        if (!result.isEmpty()) return result;
      }
      return {};
    };
    check(QTest::qWaitFor([&] { return !findPath(findPath, content).isEmpty(); }), "location field");
    frame();
    auto text = findPath(findPath, content);
    fprintf(stderr, "%s %s\n", dialog, qPrintable(text));
    text.remove(QChar(0x2066)).remove(QChar(0x2068)).remove(QChar(0x2069));
    readable &= text == "/work/home/Музыка";
    check(w->grabWindow().save(QString("/work/%1.png").arg(dialog)), "path frame");
    QTest::keyClick(w, Qt::Key_Escape);
    check(QTest::qWaitFor([&] { return !popup->property("visible").toBool(); }), "close");
    frame();
  }
  check(readable, "decoded local paths");
  fprintf(stderr, "PASS footer ux-path\n");
  qApp->quit();
  return;
}
if (qgetenv("FOOTER_MODE") == "ux-address") {
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *model = w->findChild<QObject *>("folderModel");
  auto *clipboard = QGuiApplication::clipboard();
  check(model && QTest::qWaitFor([&] { return model->property("count").toInt() == 1 && !model->property("busy").toBool(); }), "loaded");
  frame();
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  check(registry && model && QTest::qWaitFor([&] {
    return model->property("selectedCount").toInt() == 1;
  }), "select music");
  const QString path = "/work/home/Музыка 100% #1.txt";
  for (auto action : {"copyPath", "copyUri"}) {
    QVariant ok;
    check(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                                    Q_ARG(QVariant, QVariant(action))) && ok.toBool(), action);
    const bool uri = QString(action) == "copyUri";
    check(QTest::qWaitFor([&] {
      return !model->property("clipboardBusy").toBool() &&
             clipboard->text() == (uri ? QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded) : path);
    }), "clipboard address");
    QFile original(uri ? QUrl(clipboard->text()).toLocalFile() : clipboard->text());
    check(original.open(QIODevice::ReadOnly) && original.readAll() == "sentinel", "same object");
    fprintf(stderr, "opened original via %s\n", action);
  }
  const QStringList remote{"sftp://reader:password@example.org/path?token=private#secret"};
  for (int kind : {0, 1, 4}) {
    check(QMetaObject::invokeMethod(model, "copyUris", Q_ARG(QStringList, remote),
                                    Q_ARG(int, kind)), "provider selection");
    check(QTest::qWaitFor([&] {
      return !model->property("clipboardBusy").toBool() &&
             clipboard->text() == (kind == 1 ? "path" : "sftp://example.org/path") &&
             !clipboard->mimeData()->hasUrls();
    }), "remote plain text excludes secrets");
  }
  fprintf(stderr, "PASS footer ux-address\n");
  qApp->quit();
  return;
}
if (qgetenv("FOOTER_MODE") == "ux-full") {
  auto *model = w->findChild<QAbstractItemModel *>("folderModel");
  check(model && QTest::qWaitFor([&] {
    return model->rowCount() == 1 && !model->property("busy").toBool();
  }), "loaded long name");
  const auto name = QString("Очень-длинное-имя-").repeated(6) + "конец.tar.gz";
  auto *popup = w->findChild<QObject *>("propertiesDialog");
  auto *device = QTest::createTouchDevice();
  for (int method = 0; method < 3; ++method) {
    w->resize(method == 0 ? 760 : 1100, method == 0 ? 520 : 760);
    frame();
    QQuickItem *row = nullptr;
    for (auto *child : v->property("contentItem").value<QQuickItem *>()->childItems())
      if (child->property("name").toString().contains(name)) row = child;
    check(row && popup, "row and properties");
    auto *accessible = QAccessible::queryAccessibleInterface(row);
    check(accessible && accessible->text(QAccessible::Name).contains(name), "full accessible name");
    if (method == 0) {
      QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
      frame();
      QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
    } else {
      auto *button = item("propertiesButton");
      check(button->isVisible() && button->isEnabled(), "properties button");
      if (method == 1) click(button);
      else {
        const auto point = rect(button).center().toPoint();
        QTest::touchEvent(w, device).press(0, point, w);
        QTest::touchEvent(w, device).release(0, point, w);
      }
    }
    check(QTest::qWaitFor([&] { return popup->property("opened").toBool(); }), "open properties");
    frame();
    auto *label = item("propertiesDisplayName");
    check(w->grabWindow().save(QString("/work/name-%1.png").arg(method)), "full frame");
    check(label->isVisible() && label->property("text").toString().contains(name) &&
          !label->property("truncated").toBool() &&
          label->property("contentHeight").toReal() <= label->height()+1 &&
          rect(popup->property("contentItem").value<QQuickItem *>()).contains(rect(label)),
          "full wrapped name");
    QTest::keyClick(w, Qt::Key_Escape);
    check(QTest::qWaitFor([&] { return !popup->property("visible").toBool(); }), "close properties");
    frame();
    check(model->index(0,0).data().toString().contains(name) &&
          model->property("selectedCount").toInt() == 1, "selection retained");
    fprintf(stderr, "PASS full name method=%d\n", method);
  }
  const QString gone = QUrl::fromLocalFile("/work/home/Музыка 100%").toString(QUrl::FullyEncoded);
  check(QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, gone)),
        "open unavailable address");
  auto *view = item("folderView");
  check(QTest::qWaitFor([&] {
    auto *empty = view->findChild<QQuickItem *>("emptyState");
    auto *reason = empty ? empty->findChild<QQuickItem *>("emptyStateReason") : nullptr;
    return !model->property("busy").toBool() &&
           model->property("listingFailure").toString() == "missing" &&
           empty && empty->property("action").toString() == "up" &&
           reason && reason->isVisible() && !reason->property("text").toString().isEmpty();
  }), "missing location with recovery");
  check(QTest::qWaitFor([&] { return !model->property("watchError").toString().isEmpty(); }),
        "watch failure retained for retry");
  const auto watch = model->property("watchError").toString();
  check(!watch.contains("file:") && !watch.contains("%D0") &&
        !item("folderErrorBanner")->isVisible(), "no duplicate technical alert");
  frame();
  check(w->grabWindow().save("/work/missing.png"), "missing location frame");
  auto readable = [&](auto &&self, QQuickItem *i) -> bool {
    if (!i->isVisible()) return false;
    if (i->property("text").toString().contains("Музыка 100%")) return true;
    for (auto *child : i->childItems()) if (self(self, child)) return true;
    return false;
  };
  check(readable(readable, item("navigationPathBar")), "missing directory breadcrumb");
  QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
  check(QTest::qWaitFor([&] {
    return model->rowCount() == 1 && model->index(0,0).data().toString().contains(name) &&
           !model->property("busy").toBool() && model->property("listingFailure").toString().isEmpty();
  }), "return to original folder");
  fprintf(stderr, "PASS footer ux-full\n");
  qApp->quit();
  return;
}
