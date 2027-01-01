if (qgetenv("FOOTER_MODE").startsWith("names-") &&
    qgetenv("FOOTER_MODE") != "names-add" &&
    qgetenv("FOOTER_MODE") != "names-copy") {
  w->resize(1024, 760);
  auto *copy = w->findChild<QObject *>("copyDialog");
  auto *review = w->findChild<QObject *>("copyNameCheck");
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 1; }),
        "copy fixture");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto *view = item("folderView");
  QVariant selection;
  check(QTest::qWaitFor(
            [&] { return view->property("selectionCount").toInt() == 1; }) &&
            QMetaObject::invokeMethod(view, "selectionSourcesJson",
                                      Q_RETURN_ARG(QVariant, selection)),
        "capture selection");
  const auto sources = selection.toString();
  check(sources.contains("identity") && !sources.contains("\"identity\":null"),
        "source identity");
  const bool paste = qgetenv("FOOTER_MODE") == "names-paste";
  if (paste) {
    struct statx info{};
    check(statx(AT_FDCWD, "/work/out", 0, STATX_BASIC_STATS | STATX_MNT_ID,
                &info) == 0,
          "frozen destination");
    QJsonObject identity{{"deviceMajor", int(info.stx_dev_major)},
                         {"deviceMinor", int(info.stx_dev_minor)},
                         {"inode", QString::number(info.stx_ino)},
                         {"mount", QString::number(info.stx_mnt_id)},
                         {"birth", QJsonValue::Null}};
    auto target = QStringLiteral("file:///work/out");
    auto frozen = QString::fromUtf8(
        QJsonDocument(
            QJsonArray{QJsonObject{{"uri", target}, {"identity", identity}}})
            .toJson(QJsonDocument::Compact));
    check(copy && review &&
              QMetaObject::invokeMethod(
                  copy, "startPaste", Q_ARG(QVariant, sources),
                  Q_ARG(QVariant, target), Q_ARG(QVariant, frozen),
                  Q_ARG(QVariant, false)),
          "automatic paste");
  } else {
    check(copy && review &&
              QMetaObject::invokeMethod(copy, "showFor",
                                        Q_ARG(QVariant, sources),
                                        Q_ARG(QVariant, QString("/work/out")),
                                        Q_ARG(QVariant, false)),
          "mounted copy");
    auto *start = item("copyStart");
    check(QTest::qWaitFor([&] {
            return copy->property("opened").toBool() && start->isEnabled();
          }),
          "start available");
    frame();
    click(start);
  }
  check(QTest::qWaitFor([&] { return review->property("opened").toBool(); }),
        "mounted warning");
  check(QTest::qWaitFor([&] { return item("confirmCopyNames")->isEnabled(); }),
        "review result");
  frame();
  check(w->grabWindow().save("/work/mount.png"), "mounted frame");
  auto *save = review->findChild<QQuickItem *>("saveNameMap");
  check(save && save->isVisible() && save->isEnabled(), "save mounted");
  click(save);
  QFile file("/work/state/hics-fm/reports/last-name-map.json");
  check(QTest::qWaitFor([&] { return file.exists() && save->isEnabled(); }) &&
            file.open(QIODevice::ReadOnly),
        "mounted map");
  auto map = QJsonDocument::fromJson(file.readAll()).object();
  auto expected = qgetenv("FOOTER_MODE").mid(6);
  if (paste)
    expected = "unknown";
  if (expected == "smbnetfs")
    expected = "smb";
  check(map.value("profile").toString().toUtf8() == expected &&
            map.value("affected").toInt() == (paste ? 0 : 1) &&
            map.value("uncertain").toBool() == (expected != "exfat") &&
            map.value("entries")
                    .toArray()
                    .at(0)
                    .toObject()
                    .value("issues")
                    .toArray()
                    .contains("collision") == !paste,
        "mounted collision");
  check(!QFile::exists("/work/out/fresh") &&
            map.value("entries").toArray().size() == 1 &&
            map.value("entries")
                    .toArray()
                    .first()
                    .toObject()
                    .value("original")
                    .toString() == (paste ? "fresh" : "sample"),
        "complete preview before publication");
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] {
          return !review->property("visible").toBool() &&
                 !review->property("pending").toBool();
        }),
        "dismiss mounted");
  QFile target("/work/out/Sample");
  check(target.open(QIODevice::ReadOnly) && target.readAll() == "original",
        "no early mutation");
  fprintf(stderr, "PASS footer mounted %s\n", expected.constData());
  qApp->quit();
  return;
}
if (qgetenv("FOOTER_MODE") == "names-copy") {
  w->resize(1024, 760);
  auto *copy = w->findChild<QObject *>("copyDialog");
  auto *review = w->findChild<QObject *>("copyNameCheck");
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 1; }),
        "copy fixture");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto *view = item("folderView");
  QVariant selection;
  check(QTest::qWaitFor(
            [&] { return view->property("selectionCount").toInt() == 1; }) &&
            QMetaObject::invokeMethod(view, "selectionSourcesJson",
                                      Q_RETURN_ARG(QVariant, selection)),
        "capture selection");
  const auto sources = selection.toString();
  check(sources.contains("identity") && !sources.contains("\"identity\":null"),
        "source identity");
  const auto path = QStringLiteral("/work/out");
  check(copy && review &&
            QMetaObject::invokeMethod(copy, "showFor", Q_ARG(QVariant, sources),
                                      Q_ARG(QVariant, path),
                                      Q_ARG(QVariant, false)),
        "open copy");
  check(QTest::qWaitFor([&] { return copy->property("opened").toBool(); }),
        "copy opened");
  auto *body = review->property("contentItem").value<QQuickItem *>();
  check(body && !body->childItems().isEmpty(), "review body");
  auto *names = body->childItems().first();
  // Inject a profile only at the UI boundary. The destination is real ext4.
  auto run = [&](QString profile) {
    check(review->setProperty("target", path) &&
              review->setProperty("pending", true) &&
              QMetaObject::invokeMethod(names, "inspect",
                                        Q_ARG(QString, sources),
                                        Q_ARG(QString, profile)),
          "review request");
    check(QTest::qWaitFor([&] { return review->property("opened").toBool(); }),
          "open warning");
    frame();
    check(!QFile::exists("/work/out/NUL.txt"), "no early copy");
  };
  run("smb");
  check(w->grabWindow().save("/work/smb.png"), "warning frame");
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] {
          return !review->property("visible").toBool() &&
                 !review->property("pending").toBool();
        }),
        "dismiss warning");
  run("fat");
  auto *save = names->findChild<QQuickItem *>("saveNameMap");
  check(save && save->isVisible() && save->isEnabled(), "map action");
  click(save);
  QFile file("/work/state/hics-fm/reports/last-name-map.json");
  check(QTest::qWaitFor([&] { return file.exists() && save->isEnabled(); }) &&
            file.open(QIODevice::ReadOnly),
        "map saved");
  auto map = QJsonDocument::fromJson(file.readAll()).object();
  check(map.value("profile") == "fat" && map.value("affected").toInt() == 1,
        "fat map");
  click(item("confirmCopyNames"));
  QFile out("/work/out/NUL.txt");
  if (!QTest::qWaitFor([&] { return out.exists(); }, 2500)) {
    frame();
    w->grabWindow().save("/work/after.png");
  }
  check(QTest::qWaitFor([&] { return out.exists(); }) &&
            out.open(QIODevice::ReadOnly) && out.readAll() == "test" &&
            QDir("/work/out").entryList(QDir::Files).size() == 1,
        "exact name and bytes");
  fprintf(stderr, "PASS footer names-copy\n");
  qApp->quit();
  return;
}
if (qgetenv("FOOTER_MODE") == "names" ||
    qgetenv("FOOTER_MODE") == "names-add") {
  const bool adding = qgetenv("FOOTER_MODE") == "names-add";
  const int count = adding ? 2 : 5;
  const int affected = adding ? 1 : 4;
  w->resize(1024, 760);
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == count; }),
        "fixture");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  check(QTest::qWaitFor([&] {
          return item("folderView")->property("selectionCount").toInt() ==
                 count;
        }),
        "selection");
  auto *dialog = w->findChild<QObject *>("tarDialog");
  check(dialog && QMetaObject::invokeMethod(
                      dialog, "prepare", Q_ARG(QVariant, !adding),
                      Q_ARG(QVariant, adding), Q_ARG(QVariant, QString())),
        "zip prepare");
  auto *save = dialog->findChild<QQuickItem *>("saveNameMap");
  check(save, "zip save action");
  check(QTest::qWaitFor([&] {
          return dialog->property("opened").toBool() && save->isVisible() &&
                 save->isEnabled();
        }),
        "zip review");
  frame();
  check(w->grabWindow().save("/work/review.png"), "review frame");
  check(dialog->findChild<QQuickItem *>("nameReviewRows")
                ->property("count")
                .toInt() == affected,
        "all findings");
  int collisions = 0, restricted = 0;
  auto visit = [&](auto &&self, QQuickItem *parent) -> void {
    if (parent->objectName() == "nameRiskRow" && parent->isVisible()) {
      auto text = parent->property("text").toString();
      if (text.contains("Readme") || text.contains("README")) {
        check(text.contains("Регистр или написание"), "collision reason");
        ++collisions;
      } else {
        check(text.contains("Недопустимое имя"), "character reason");
        ++restricted;
      }
    }
    for (auto *child : parent->childItems())
      self(self, child);
  };
  visit(visit, dialog->findChild<QQuickItem *>("nameReviewRows"));
  check(collisions == (adding ? 1 : 2) && restricted == (adding ? 0 : 2),
        "visible reasons");
  check(item("tarConfirm")->isEnabled() == adding,
        "confirmation available only without secret");
  click(save);
  QFile file("/work/state/hics-fm/reports/last-name-map.json");
  check(QTest::qWaitFor([&] { return file.exists() && save->isEnabled(); }),
        "map publication");
  check(file.open(QIODevice::ReadOnly), "map read");
  auto map = QJsonDocument::fromJson(file.readAll()).object();
  check(map.value("profile") == "zip" &&
            map.value("affected").toInt() == affected &&
            map.value("uncertain").toBool(),
        "map header");
  QSet<QString> proposed, original;
  for (auto value : map.value("entries").toArray()) {
    auto entry = value.toObject();
    auto name = entry.value("original").toString();
    auto next = entry.value("proposed").toString();
    QFile src("/work/home/" + name);
    check(src.open(QIODevice::ReadOnly) && src.readAll() == name.toUtf8(),
          "source unchanged");
    check(!next.isEmpty() && !next.contains(':') && next != "NUL.txt",
          "portable suggestion");
    proposed.insert(next.toCaseFolded());
    original.insert(name);
  }
  check(original.size() == (adding ? 1 : 5) &&
            proposed.size() == original.size(),
        "map bijection");
  check(QDir("/work/home").entryList(QDir::Files).size() == count,
        "no early zip");
  if (adding) {
    check(original.contains("README") && proposed.contains("readme (3)"),
          "implicit directory and occupied suffix");
    QFile old("/work/archive-before"), now("/work/home/archive.zip");
    check(old.open(QIODevice::ReadOnly) && now.open(QIODevice::ReadOnly) &&
              old.readAll() == now.readAll(),
          "unchanged archive bytes");
  }
  frame();
  check(w->grabWindow().save("/work/map.png"), "map frame");
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !dialog->property("visible").toBool(); }),
        "cancel");
  fprintf(stderr, "PASS footer names\n");
  qApp->quit();
  return;
}
