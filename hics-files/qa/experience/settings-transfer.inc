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
    press("profileExport");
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
    check(w->grabWindow().save("/work/import.png"), "capture");
    press("profileApply");
    check(style->property("checked").toBool(), "applied");
    press("profileBackup");
    check(panel->property("backup").toBool(), "backup preview");
    check(w->grabWindow().save("/work/rollback.png"), "capture");
    press("profileApply");
    check(!style->property("checked").toBool(), "rolled back");
  } else {
    press("profilePreview");
    check(panel->property("preview").toString().contains("selection_boxes"), "persistent diff");
  }
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !panel->property("visible").toBool(); }), "closed");
  fprintf(stderr, "PASS footer transfer restart=%d\n", restart);
  qApp->quit();
  return;
}
