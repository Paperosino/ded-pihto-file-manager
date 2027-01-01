if (qgetenv("FOOTER_MODE").startsWith("transfer")) {
  const bool restart = qgetenv("FOOTER_MODE").endsWith("-restart");
  auto *panel = w->findChild<QObject *>("settingsTransfer");
  auto *style = item("qtAppearanceAction");
  check(panel && !style->property("checked").toBool(), "original theme");
  check(QMetaObject::invokeMethod(item("settingsTransferAction"), "triggered"), "transfer action");
  check(QTest::qWaitFor([&] { return panel->property("opened").toBool(); }), "open transfer");
  auto press = [&](const char *name) {
    auto *button = panel->findChild<QQuickItem *>(name);
    check(button && button->isVisible() && button->isEnabled(), name);
    frame();
    QSignalSpy activated(button, SIGNAL(clicked()));
    click(button);
    check(activated.count() == 1, "button activation");
    check(QTest::qWaitFor([&] { return panel->property("available").toBool(); }), "transfer timeout");
    frame();
  };
  const QString path = "/work/config/hics-fm/settings-export.toml";
  if (!restart) {
    press("profilePreview");
    check(panel->property("failed").toBool() &&
          !panel->property("status").toString().isEmpty() &&
          !panel->findChild<QQuickItem *>("profileApply")->isVisible(),
          "missing file cannot be applied");
    check(w->grabWindow().save("/work/missing.png"), "capture missing file");
    press("profileExport");
    check(!panel->property("failed").toBool(), "clear missing file alert");
    QFile output(path);
    check(output.open(QIODevice::ReadOnly), "profile created");
    auto data = output.readAll();
    check(data.contains("ui_scale") && !data.contains("telemetry"), "safe export");
    output.close();
    check(output.open(QIODevice::WriteOnly | QIODevice::Truncate), "replace fixture");
    const QByteArray fixture = "version=1\n[view]\nqt_appearance=true\nselection_boxes=true\n";
    check(output.write(fixture) == fixture.size(), "write fixture");
    output.close();
    press("profilePreview");
    check(panel->property("preview").toString().contains("qt_appearance") &&
          !style->property("checked").toBool(), "nonmutating preview");
    auto checkReview = [&](bool rollback) {
      auto *root = panel->property("contentItem").value<QQuickItem *>();
      auto findRow = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
        if (node->isVisible() && node->objectName().startsWith("profileChange") &&
            node->property("title").toString() ==
                QCoreApplication::translate("SettingsCenter", "Selection checkboxes"))
          return node;
        for (auto *child : node->childItems())
          if (auto *match = self(self, child))
            return match;
        return nullptr;
      };
      auto *row = root ? findRow(findRow, root) : nullptr;
      const auto enabled = QCoreApplication::translate("SettingsTransfer", "On");
      const auto fallback = QCoreApplication::translate("SettingsTransfer", "Default");
      check(row && row->property("before").toString() == (rollback ? enabled : fallback) &&
            row->property("after").toString() == (rollback ? fallback : enabled),
            "human-readable settings and direction");
      auto *apply = panel->findChild<QQuickItem *>("profileApply");
      check(apply && apply->property("highlighted").toBool() &&
            QRectF(QPointF(), w->size()).contains(rect(apply)), "visible primary action");
    };
    checkReview(false);
    check(w->grabWindow().save("/work/import.png"), "capture");
    press("profileApply");
    check(style->property("checked").toBool(), "applied");
    press("profileBackup");
    check(panel->property("backup").toBool(), "backup preview");
    checkReview(true);
    check(w->grabWindow().save("/work/rollback.png"), "capture");
    press("profileApply");
    check(!style->property("checked").toBool(), "rolled back");
  } else {
    press("profilePreview");
    check(panel->property("preview").toString().contains("selection_boxes"), "persistent diff");
    QFile output(path);
    check(output.open(QIODevice::WriteOnly | QIODevice::Truncate), "replace portable fixture");
    const QByteArray all =
        "version=1\n[view]\nqt_appearance=true\nselection_boxes=true\nsize_units=\"iec\"\n"
        "single_click_open=true\nhover_preview=true\nlist_thumbnail_size=48\n"
        "row_rules=31\nicon_caption=2\n[interaction]\nautoscroll_max_px_s=1600\n"
        "drag_open_folder_ms=800\nrename_select_basename_only=false\n"
        "[a11y]\nui_scale=200\nreduce_motion=true\nhigh_contrast=true\ncompact_rows=true\ntheme_mode=2\n";
    check(output.write(all) == all.size(), "write portable fixture");
    output.close();
    press("profilePreview");
    auto *root = panel->property("contentItem").value<QQuickItem *>();
    QSet<QString> titles;
    QQuickItem *last = nullptr;
    auto collect = [&](auto &&self, QQuickItem *node) -> void {
      if (node->isVisible() && node->objectName().startsWith("profileChange")) {
        const auto title = node->property("title").toString();
        const auto value = node->property("after").toString();
        check(!title.isEmpty() && !title.contains('_') && !title.startsWith("view.") &&
              !title.startsWith("a11y.") && !title.startsWith("interaction.") &&
              !value.isEmpty() && value != "NaN" && value != "true" && value != "false",
              "untranslated portable field");
        titles.insert(title);
        if (node->objectName() == "profileChange17") last = node;
      }
      for (auto *child : node->childItems())
        self(self, child);
    };
    check(root, "preview content");
    collect(collect, root);
    check(titles.size() == 18 && !style->property("checked").toBool(), "18 preview rows only");
    check(w->grabWindow().save("/work/all.png"), "capture full preview");
    check(last, "last setting");
    w->resize(640, 480);
    frame();
    auto *apply = panel->findChild<QQuickItem *>("profileApply");
    const auto window = QRectF(QPointF(), w->size());
    check(w->size() == QSize(640, 480) && apply && window.contains(rect(apply)),
          "narrow primary action");
    auto fullyVisible = [&] {
      const auto bounds = rect(last);
      for (auto *parent = last->parentItem(); parent; parent = parent->parentItem())
        if (parent->clip() && !rect(parent).contains(bounds))
          return false;
      return window.contains(bounds) && !bounds.intersects(rect(apply));
    };
    check(!fullyVisible(), "long diff requires scrolling");
    const QPoint point(320, 260);
    for (int i = 0; i < 96 && !fullyVisible(); ++i) {
      QWheelEvent wheel(point, w->mapToGlobal(point), {}, QPoint(0, -120),
                        Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
      QCoreApplication::sendEvent(w, &wheel);
      frame();
    }
    check(QTest::qWaitFor(fullyVisible), "last setting above footer");
    check(w->grabWindow().save("/work/narrow.png"), "capture narrow preview");
  }
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !panel->property("visible").toBool(); }), "closed");
  fprintf(stderr, "PASS footer transfer restart=%d\n", restart);
  qApp->quit();
  return;
}
