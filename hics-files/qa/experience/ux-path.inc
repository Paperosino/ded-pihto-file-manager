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
