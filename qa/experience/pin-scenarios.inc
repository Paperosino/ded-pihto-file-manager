if (phase == "pin" || phase == "recheck") {
  pinWindow = w;
  w->resize(1024, 1640);
  frame();
  auto geometry = [&] {
    QList<QRectF> positions;
    for (const auto *name :
         {"place-section/recent", "place-section/places", "place-root"}) {
      auto row = lookup(side, name);
      check(row, name);
      positions.append(rect(row));
    }
    return positions;
  };
  auto remote = [&](QString name, QString uri) {
    QMimeData mime;
    mime.setUrls({QUrl(uri)});
    auto stable = geometry();
    check(w->setProperty("draggedFolderUri", uri), "remote offer");
    frame();
    check(stable == geometry(), "folder offer shifted rows");
    deliver(name, &mime, Qt::CopyAction);
    w->setProperty("draggedFolderUri", "");
    wait(opened, "drop editor");
  };
  auto fromServer = [&](QString target, QString uri) {
    auto button = lookup(side, "storageButton");
    check(button, "storage button");
    wait(
        [&] {
          auto old = w->findChild<QObject *>("storageDialog");
          return (!old || !old->property("visible").toBool()) && closed() &&
                 button->isEnabled();
        },
        "previous dialogs gone");
    QTest::mouseMove(w, rect(button).center().toPoint());
    frame();
    QSignalSpy openedByClick(side, SIGNAL(storageRequested()));
    click(button);
    check(openedByClick.size() == 1, "storage button activated");
    auto root = w->contentItem();
    auto panel = w->findChild<QObject *>("storageDialog");
    wait([&] { return panel && panel->property("opened").toBool(); },
         "storage opened");
    wait(
        [&] {
          return lookup(root, "serverAddress") &&
                 lookup(root, "serverAddress")->isEnabled();
        },
        "server address");
    auto address = lookup(root, "serverAddress");
    address->setProperty("text", uri);
    auto source = lookup(root, "pinServerFavorite");
    wait([&] { return source && source->isEnabled(); }, "server source");
    auto stable = geometry();
    auto start = rect(source).center().toPoint();
    auto serial = w->property("dropSerial");
    check(!hints(root), "no idle hint");
    QTest::mouseMove(w, start);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
    QTest::mouseMove(w, start - QPoint(40, 0));
    QTest::mouseMove(w, start - QPoint(100, 0));
    wait(
        [&] {
          return side->property("serverOffer") == uri && lookup(side, target);
        },
        "server offer");
    check(stable == geometry(), "server drag shifted rows");
    auto to = rect(lookup(side, target)).center().toPoint();
    QTest::mouseMove(w, to);
    QTest::mouseMove(w, to + QPoint(2, 1));
    frame();
    check(w->grabWindow().save("/work/" + target + ".png"), "server hover");
    auto cursor = side->property("serverPoint").toPointF();
    fprintf(stderr, "hover %.1f,%.1f hints=%d\n", cursor.x(), cursor.y(),
            hints(root));
    check(hints(root) == 1, "one server hint");
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, to);
    fprintf(stderr, "server %s release %d,%d\n", qPrintable(target), to.x(),
            to.y());
    wait(opened, "server drop");
    wait([&] { return !panel->property("visible").toBool(); },
         "server dismissed");
    check(!hints(root), "hint cleared");
    check(d->property("targetUri") == uri &&
              w->property("dropSerial") == serial,
          "server URI without transfer");
  };
  const QString sftp = "sftp://offline.invalid/dir";
  const QString smb = "smb://offline.invalid/share";
  if (phase == "pin") {
    auto list = item("listViewport");
    QQuickItem *row = nullptr;
    wait(
        [&] {
          return QMetaObject::invokeMethod(list, "itemAtIndex",
                                           Q_RETURN_ARG(QQuickItem *, row),
                                           Q_ARG(int, 0)) &&
                 row;
        },
        "local folder");
    auto start = row->mapToScene(QPointF(90, row->height() / 2)).toPoint();
    QTest::mouseMove(w, start);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
    QTest::mouseMove(w, start + QPoint(40, 0));
    QTest::mouseMove(w, start + QPoint(100, 0));
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier,
                        start + QPoint(100, 0));
    check(offered, "local folder drag");
    wait(opened, "local drop");
    check(text() == "local", "local title");
    save();
    auto recent = lookup(side, "place-section/recent");
    check(recent, "recent header");
    click(recent);
    wait([&] { return ready() && (m->property("collapsed").toInt() & 4); },
         "collapse recent");
    remote("pinHeader-recent", sftp);
    check(d->property("originalSection").toString() ==
              QChar(31) + QStringLiteral("recent"),
          "collapsed group");
    QTest::keyClick(w, Qt::Key_Escape);
    wait(closed, "cancel on collapsed");
    click(lookup(side, "place-section/recent"));
    wait([&] { return ready() && !(m->property("collapsed").toInt() & 4); },
         "expand recent");
    remote("pinBlank", "smb://offline.invalid/blank");
    check(d->property("originalSection").toString().isEmpty(), "blank prompts for group");
    QTest::keyClick(w, Qt::Key_Escape);
    wait(closed, "cancel blank");
    remote("pinHeader-devices", sftp);
    QTest::keyClick(w, Qt::Key_Escape);
    wait(closed, "escape");
    fromServer("pinHeader-devices", sftp);
    field->setProperty("text", "Remote");
    save();
    fromServer("pinHeader-recent", smb);
    field->setProperty("text", "Share");
    save();
    remote("pinGap-root", sftp);
    field->setProperty("text", "Other");
    save();
  } else {
    auto list = item("placesList");
    w->setProperty("draggedFolderUri", sftp);
    frame();
    auto gap = lookup(list, "pinGap-root");
    check(gap, "edge gap");
    w->resize(1024, w->height() -
                        qRound(rect(list).bottom() - rect(gap).center().y()) +
                        8);
    frame();
    auto bottom = rect(gap).center().toPoint();
    check(rect(list).contains(bottom) && rect(list).bottom() - bottom.y() < 20,
          "edge geometry");
    auto y = list->property("contentY").toReal();
    QMimeData mime;
    mime.setUrls({QUrl(sftp)});
    QDragEnterEvent edge(bottom, Qt::CopyAction, &mime, Qt::LeftButton,
                         Qt::NoModifier);
    QCoreApplication::sendEvent(w, &edge);
    wait([&] { return list->property("contentY").toReal() > y; },
         "edge scroll");
    QDragLeaveEvent leave;
    QCoreApplication::sendEvent(w, &leave);
    w->setProperty("draggedFolderUri", "");
    w->resize(1024, 1640);
    frame();
    check(closed(), "no action on drag leave");
    remote("pinHeader-devices", sftp);
    check(text() == "Remote" && !d->property("bookmarkId").toString().isEmpty(),
          "repeat");
    QTest::keyClick(w, Qt::Key_Escape);
    wait(closed, "repeat close");
  }
  fprintf(stderr, "PASS bookmarks %s\n", phase.constData());
  qApp->quit();
  return;
}
