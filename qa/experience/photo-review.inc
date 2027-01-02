if (qgetenv("FOOTER_MODE").startsWith("photos")) {
  const bool restart = qgetenv("FOOTER_MODE") == "photos-restart";
  auto *dialog = w->findChild<QObject *>("photoReview");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *folder = w->findChild<QObject *>("folderModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      for (auto *o : w->findChildren<QObject *>()) {
        if (o->objectName().startsWith("photo"))
          qWarning() << o->objectName() << o->property("requestedUri") << o->property("errorCode")
                     << o->property("annotationStatus") << o->property("error");
      }
      w->grabWindow().save("/work/failure.png");
    }
    check(ok,why);
  };
  require(dialog && registry && folder, "review objects");
  require(QTest::qWaitFor([&] { return folder->property("count").toInt() == 3 &&
      !folder->property("busy").toBool() && w->isActive(); }), "folder ready");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  require(QTest::qWaitFor([&] { return folder->property("selectedCount").toInt() == 3; }), "select photos");
  frame();
  QVariant ok;
  require(QMetaObject::invokeMethod(registry,"dispatch",Q_RETURN_ARG(QVariant,ok),
              Q_ARG(QVariant,QVariant("photoReview"))) && ok.toBool(), "review dispatch");
  auto *reference = item("photoPixels0");
  auto *candidate = item("photoPixels1");
  auto *loader = w->findChild<QObject *>("photoPreview1");
  require(QTest::qWaitFor([&] { return reference->isVisible() && candidate->isVisible(); },7000),
          "both images loaded");
  frame();
  auto pixel = [&](QQuickItem *i) {
    auto shot = w->grabWindow();
    return shot.pixelColor((rect(i).center()*shot.devicePixelRatio()).toPoint());
  };
  require(pixel(reference).red()>240 && pixel(candidate).green()>110, "landscape and portrait");
  w->grabWindow().save("/work/compare.png");
  auto press = [&](QQuickItem *i) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, rect(i).center().toPoint());
  };
  auto *direction = item("photoDirection");
  auto *zoom = item("photoZoom");
  auto *leftHeader = item("photoHeader0");
  auto *rightHeader = item("photoHeader1");
  auto active = [&](int slot) {
    return dialog->property("activeSlot").toInt() == slot &&
           leftHeader->property("checked").toBool() == (slot == 0) &&
           rightHeader->property("checked").toBool() == (slot != 0);
  };
  auto fitText = zoom->property("text").toString();
  require(active(0) && !fitText.isEmpty() && !zoom->property("checked").toBool(),
          "active reference and shared fit");
  click(candidate);
  require(active(1), "select candidate on image");
  leftHeader->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Space);
  frame();
  require(active(0), "reference keyboard activation");
  auto arrangement = [&](bool stacked) {
    auto a = rect(reference), b = rect(candidate);
    return !a.intersects(b) && a.height() > 0 && b.height() > 0 &&
           (stacked ? a.bottom() <= b.top() : a.right() <= b.left());
  };
  if (dialog->property("stacked").toBool()) click(direction);
  require(arrangement(false), "side by side");
  click(direction);
  require(arrangement(true) && active(0) && pixel(reference).red()>240 &&
          pixel(candidate).green()>110, "stacked fit");
  require(w->grabWindow().save("/work/stacked.png"), "capture stacked");
  click(direction);
  require(arrangement(false), "restore side by side");
  QFile events;
  require(events.open(::open("/work/tools/events", O_RDWR | O_NONBLOCK | O_CLOEXEC),
                      QIODevice::ReadWrite | QIODevice::Unbuffered, QFileDevice::AutoCloseHandle),
          "open decoder events");
  QByteArray trace;
  auto drain = [&] {
    char bytes[128];
    const auto n = ::read(events.handle(), bytes, sizeof(bytes));
    if (n > 0) trace.append(bytes,n);
  };
  press(item("photoZoom"));
  require(QTest::qWaitFor([&] { drain(); return trace.contains("UX_HELD"); },3000),
          "actual decoder entered");
  require(!trace.contains("UX_RELEASE"), "decoder still active");
  require(loader && loader->property("busy").toBool(), "region in flight");
  press(item("photoNext"));
  require(dialog->property("candidate").toInt()==2, "advance while busy");
  require(QTest::qWaitFor([&] { return reference->isVisible() && candidate->isVisible() &&
            loader->property("requestedUri").toString().endsWith("/c.png"); },7000), "next region");
  frame();
  require(pixel(reference).red()>240 && pixel(candidate).blue()>240, "no stale pixels");
  require(active(2) && zoom->property("checked").toBool() &&
          zoom->property("text").toString() != fitText &&
          zoom->property("text").toString().contains("1:1"), "shared native pixels and candidate");
  for (auto *i : {reference,candidate}) {
    auto size = i->property("sourceSize").toSize();
    require(size.width()>100 && qAbs(size.width()-i->width()*w->devicePixelRatio())<1 &&
            qAbs(size.height()-i->height()*w->devicePixelRatio())<1, "linked native scale");
  }
  auto *flag = item("photoPick2");
  QQuickItem *score = nullptr;
  for (auto *button : flag->parentItem()->childItems())
    if (button->objectName() == "photoRating2_4") score = button;
  require(score, "rating button");
  auto saved = [&](QQuickItem *i) {
    return QTest::qWaitFor([&] { return i->isEnabled() && i->property("checked").toBool(); },7000);
  };
  require(QTest::qWaitFor([&] {return flag->isEnabled();}), "editable");
  if (!restart) {
    click(flag);
    require(saved(flag), "saved pick");
    click(score);
  }
  require(saved(score) && saved(flag), "rating and flag persisted");
  frame();
  drain();
  require(!trace.contains("UX_RELEASE"), "old worker cancelled");
  require(pixel(candidate).blue()>240, "candidate retained");
  w->grabWindow().save(restart ? "/work/restart.png" : "/work/actual.png");
  click(item("photoClose"));
  require(QTest::qWaitFor([&] { return !dialog->property("visible").toBool(); }), "close");
  fprintf(stderr,"PASS footer photos fit native advance flag rating restart=%d\n",restart);
  qApp->quit();
  return;
}
