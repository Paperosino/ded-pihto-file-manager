if (!qgetenv("RENAME_TAGS").isEmpty()) {
  const auto mode = qgetenv("RENAME_TAGS");
  const bool photo = mode == "photo";
  const auto *relevant = photo ? "chip_taken" : "chip_track";
  const auto *extra = photo ? "chip_track" : "chip_taken";
  check(item(relevant) && item(relevant)->isVisible() && item(extra) &&
        !item(extra)->isVisible(), "suggested metadata fields");
  press("batchAllTags");
  check(item(extra)->isVisible(), "explicit metadata fields");
  press("batchAllTags");
  check(!item(extra)->isVisible(), "return to suggestions");
  auto set = [&](QQuickItem *input, QString value) {
    input->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(value);
    QCoreApplication::sendEvent(input, &ime);
    check(input->property("text") == value, "editor");
    check(QTest::qWaitFor(idle, 15000), "preview ready");
  };
  auto rows = [&] { return dialog->property("rows").value<QJSValue>(); };
  set(field, photo ? "{artist}" : "{taken}");
  check(rows().property(0).property("error").toString() ==
                (photo ? "rename.artist_missing" : "rename.taken_missing") &&
            !batch->property("canApply").toBool(),
        "missing");
  set(field, photo ? "{camera}" : "{artist}");
  check(dialog->property("conflictRows")
                    .value<QJSValue>()
                    .property("length")
                    .toInt() == 2 &&
            !batch->property("canApply").toBool(),
        "collision");
  QString rule =
      photo ? "{taken}-{camera|lower|slug}" : "{track}-{artist|lower|slug}";
  press("renameHelp");
  check(item("renameHelp")->property("checked").toBool(), "help expanded");
  press("renameHelp");
  check(!item("renameHelp")->property("checked").toBool(), "help collapsed");
  field->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  press(photo ? "chip_taken" : "chip_track");
  QInputMethodEvent separator;
  separator.setCommitString("-");
  QCoreApplication::sendEvent(field, &separator);
  press("renameBuilder");
  press(photo ? "chip_camera" : "chip_artist");
  press("transform_upper");
  press("transform_lower");
  press("removeStep0");
  press("transform_slug");
  auto frame = [&] {
    QSignalSpy rendered(w, &QQuickWindow::frameSwapped);
    w->update();
    check(rendered.wait(2000), "rendered");
  };
  check(QTest::qWaitFor(idle, 15000), "chain ready");
  frame();
  auto *insert = item("insertChain");
  auto *scroll = insert->parentItem();
  while (scroll && !scroll->property("contentY").isValid())
    scroll = scroll->parentItem();
  check(scroll, "settings scroll");
  auto inside = [&](QQuickItem *control) {
    return control->isVisible() && scroll->boundingRect()
                                       .adjusted(-1, -1, 1, 1)
                                       .contains(control->mapRectToItem(
                                           scroll, control->boundingRect()));
  };
  frame();
  check(w->grabWindow().save("/work/chain.png"), "chain frame");
  check(inside(field) && inside(insert) && inside(item("renameBuilder")) &&
            !item("batchRenameMode")->isVisible() &&
            scroll->property("contentY").toReal() == 0,
        "chain fully visible without scrolling");
  press("insertChain");
  check(field->property("text") == rule, "assembled rule");
  check(QTest::qWaitFor(
            [&] {
              auto *span = item("renameSyntax");
              return idle() && span && span->width() > 0 &&
                     rows().property(0).property("new").toString().size() > 3 &&
                     batch->property("canApply").toBool();
            },
            15000),
        "syntax and preview");
  auto expected = [&](int i) {
    return photo ? QString("2024-02-0%1-camera-alpha.jpg").arg(i)
                 : QString("0%1-test-band.mp3").arg(i);
  };
  for (int i = 1; i <= 2; ++i) {
    check(rows().property(i - 1).property("new").toString() == expected(i) &&
              !QFile::exists("/work/home/" + expected(i)),
          "final names before writes");
  }
  check(batch->property("canApply").toBool(), "can apply");
  set(item("batchRenamePresetName"), "Tags");
  press("batchRenameSavePreset");
  check(QTest::qWaitFor([&] {
          return item("batchRenamePresets")->property("count").toInt() == 1;
        }),
        "saved");
  QFile config("/work/config/hics-fm/config.toml");
  check(config.open(QIODevice::ReadOnly) &&
            config.readAll().contains(rule.toUtf8()),
        "portable rule");
  set(field, "other-{nn}");
  press("batchRenamePresets");
  QTest::keyClick(w, Qt::Key_Home);
  QTest::keyClick(w, Qt::Key_Return);
  check(QTest::qWaitFor([&] {
          return idle() && field->property("text") == rule &&
                 rows().property(1).property("new").toString() == expected(2);
        }),
        "reload saved rule");
  frame();
  frame();
  check(w->grabWindow().save("/work/plan.png"), "save frame");
  auto *group = item("renamePresetGroup");
  check(group && inside(group) && inside(item("batchRenameMode")) &&
            inside(item("batchRenameScope")) && inside(field) &&
            inside(item("batchRenameSavePreset")) &&
            qAbs(group->mapToItem(scroll, QPointF(0, group->height())).y() -
                 scroll->height()) <= 1,
        "preset group and viewport boundary");
  press("batchRenameApply");
  check(QTest::qWaitFor([&] {
          return QFile::exists("/work/home/" + expected(1)) &&
                 QFile::exists("/work/home/" + expected(2)) &&
                 !batch->property("busy").toBool();
        }),
        "actual rename");
  fprintf(stderr, "PASS rename %s\n", mode.constData());
  qApp->quit();
  return;
}
