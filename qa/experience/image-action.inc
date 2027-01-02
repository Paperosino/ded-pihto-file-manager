if (qgetenv("FOOTER_MODE").startsWith("image")) {
  const bool pdf = qgetenv("FOOTER_MODE") == "images";
  auto *dialog = w->findChild<QObject *>("imageActionDialog");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *folder = w->findChild<QObject *>("folderModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      fprintf(stderr, "error=%s\n", qPrintable(folder->property("creationError").toString()));
      w->grabWindow().save("/work/failure.png");
    }
    check(ok, why);
  };
  const int expected = pdf ? 2 : 1;
  require(QTest::qWaitFor([&] { return folder->property("count").toInt() == expected &&
      !folder->property("busy").toBool() && w->isActive(); }), "folder ready");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  require(QTest::qWaitFor([&] { return folder->property("selectedCount").toInt() == expected; }), "select images");
  frame();
  QVariant ok;
  require(dialog && registry && QMetaObject::invokeMethod(registry, "dispatch",
      Q_RETURN_ARG(QVariant, ok), Q_ARG(QVariant, QVariant("imageActions"))) && ok.toBool(),
      "image actions dispatch");
  auto *save = item("imageActionSave");
  auto *name = item("imageActionName");
  require(QTest::qWaitFor([&] { return dialog->property("opened").toBool() && save->isEnabled(); }),
          "image dialog");
  frame();
  require(item("imagePages")->property("count").toInt() == (pdf ? 2 : 1), "source count");
  if (qgetenv("FOOTER_MODE") == "image-private") {
    auto *note = item("imagePrivacy");
    require(item("imageOutputSummary")->property("text").toString().contains("96 × 192"),
            "EXIF orientation applied to output dimensions");
    require(dialog->property("privacy").toInt() == 7 && note->isVisible() &&
            note->property("text").toString().contains("GPS"), "three EXIF flags");
    name->setProperty("text", "result");
    frame();
    require(w->grabWindow().save("/work/privacy.png"), "capture");
    click(save);
    require(QTest::qWaitFor([&] { return !dialog->property("visible").toBool() &&
        QFile::exists("/work/home/result.png"); }, 12000), "privacy export");
    fprintf(stderr, "PASS footer image privacy review and export\n");
    qApp->quit();
    return;
  }
  if (pdf) {
    auto *page = item("imagePages")->property("currentItem").value<QQuickItem *>();
    auto *down = page ? page->findChild<QQuickItem *>("moveImageDown0") : nullptr;
    require(down && down->isEnabled(), "page move button");
    click(down);
    auto *pages = item("imagePages");
    auto at = [&](int index) {
      return pages->hasActiveFocus() && pages->property("currentIndex").toInt() == index;
    };
    require(at(1), "follow moved page");
    QTest::keyClick(w, Qt::Key_Down, Qt::AltModifier);
    require(at(1), "last page stays last");
    QTest::keyClick(w, Qt::Key_Up, Qt::AltModifier);
    require(at(0), "page up");
    QTest::keyClick(w, Qt::Key_Down, Qt::AltModifier);
    require(at(1), "page down");
    frame();
    const auto location = pages->mapToScene(QPointF(30, pages->height() / 4)).toPoint();
    const auto fullName = "1. b-" + QString(120, 'w') + ".jpg";
    auto visibleName = [&](auto &&self, QQuickItem *node, bool clipped) -> bool {
      if (!node->isVisible()) return false;
      if (node->property("text").toString() == fullName &&
          node->property("truncated").isValid() &&
          node->property("truncated").toBool() == clipped)
        return true;
      for (auto *child : node->childItems())
        if (self(self, child, clipped)) return true;
      return false;
    };
    auto hintShown = [&] { return visibleName(visibleName, w->contentItem(), false); };
    require(visibleName(visibleName, pages, true) && !hintShown(), "page name truncated");
    QTest::mouseMove(w, location);
    require(QTest::qWaitFor(hintShown), "full elided page name");
    require(w->grabWindow().save("/work/full-name.png"), "capture page hint");
    QTest::mouseMove(w, QPoint(1, 1));
    require(QTest::qWaitFor([&] { return !hintShown(); }), "hint released");
  } else {
    click(item("imageRotate"));
    for (int i = 0; i < 6; ++i) click(item("imageResize"));
  }
  name->setProperty("text", "result");
  if (!pdf) {
    auto output = [&] { return item("imageOutputSummary")->property("text").toString(); };
    require(dialog->property("privacy").toInt() == -3, "PNG skips JPEG-specific warning");
    require(QTest::qWaitFor([&] { return output().contains("result.png") &&
        output().contains("160 × 320"); }), "rotated output size");
    dialog->setProperty("format", "jpeg");
    require(output().contains("result.jpeg") && output().contains("160 × 320") &&
            output().contains('\n'), "JPEG warning preserves output name");
    dialog->setProperty("format", "png");
  }
  frame();
  w->grabWindow().save("/work/image.png");
  auto done = [&] { return !folder->property("creatingDirectory").toBool(); };
  const QString path = pdf ? "/work/home/result.pdf" : "/work/home/result.png";
  auto press = [&](QQuickItem *button) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, rect(button).center().toPoint());
  };
  press(save);
  require(!done(), "started");
  press(item("imageActionCancel"));
  require(QTest::qWaitFor(done, 10000) && !QFile::exists(path), "cancel before publication");
  if (!dialog->property("visible").toBool()) {
    require(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
              Q_ARG(QVariant, QVariant("imageActions"))) && ok.toBool(), "reopen");
    frame();
    name->setProperty("text", "result");
    if (pdf) {
      auto *page = item("imagePages")->property("currentItem").value<QQuickItem *>();
      click(page->findChild<QQuickItem *>("moveImageDown0"));
    } else {
      click(item("imageRotate"));
      for (int i = 0; i < 6; ++i) click(item("imageResize"));
    }
  }
  QFile file(path);
  require(file.open(QIODevice::NewOnly | QIODevice::WriteOnly) && file.write("keep") == 4, "fixture");
  file.close();
  frame();
  click(save);
  require(QTest::qWaitFor(done, 10000) && dialog->property("visible").toBool() &&
          !folder->property("creationError").toString().isEmpty() &&
          file.open(QIODevice::ReadOnly) && file.readAll() == "keep", "collision");
  file.close();
  require(file.remove(), "remove collision fixture");
  frame();
  click(save);
  require(QTest::qWaitFor([&] { return done() && !dialog->property("visible").toBool(); }, 12000)
          && file.size() > 128, "save image");
  if (!pdf) require(QImage(path).size() == QSize(160, 320), "rotation and resize");
  fprintf(stderr,"PASS footer images cancel collision export\n");
  qApp->quit();
  return;
}
