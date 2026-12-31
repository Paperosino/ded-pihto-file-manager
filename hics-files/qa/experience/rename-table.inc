if (qgetenv("RENAME_TAGS") == "table" || qgetenv("RENAME_TAGS") == "stale") {
  const bool stale = qgetenv("RENAME_TAGS") == "stale";
  press("renameSheet");
  auto *input = item("renameSheetInput");
  check(input && QTest::qWaitFor(idle), "table ready");
  press("copyRenameSheet");
  const auto exported = QGuiApplication::clipboard()->text();
  auto lines = exported.split('\n');
  check(lines.size() == 3 && lines.first() == "id\toriginal\tresult" &&
            exported.contains(":first\\nline.txt") &&
            exported.contains(":second.txt"),
        "lossless TSV");
  press("renameRawTable");
  auto edit = [&](const QString &text) {
    input->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(text);
    QCoreApplication::sendEvent(input, &ime);
    check(input->property("text") == text, "full TSV input");
    check(QTest::qWaitFor([&] { return !batch->property("busy").toBool(); }),
          "parsed");
  };
  auto reject = [&](const QString &text) {
    edit(text);
    check(!batch->property("canApply").toBool() &&
              !item("batchRenameApply")->isEnabled(),
          "invalid sheet blocked");
  };
  const auto oversized = exported + QString(16385, 'x');
  reject(oversized);
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
  check(QGuiApplication::clipboard()->text() == oversized,
        "oversize clipboard");
  edit(exported);
  check(batch->property("canApply").toBool(), "previous preview");
  press("pasteRenameSheet");
  check(QTest::qWaitFor([&] {
          return input->property("pasteFailed").toBool() &&
                 !batch->property("busy").toBool() &&
                 !item("batchRenameApply")->isEnabled() &&
                 !batch->property("canApply").toBool();
        }),
        "truncated paste cannot apply old plan");
  reject(lines[0] + "\n" + lines[1] + "\n" + lines[1]);
  reject(lines[0] + "\n" + lines[1]);
  const QString source = "/work/home/first\nline.txt";
  for (int n = 1; n <= 2; n++) {
    auto cells = lines[n].split('\t');
    check(cells.size() == 3, "column count");
    cells[2] = cells[1] == ":second.txt" ? ":two.txt" : ":one\\nnew.txt";
    lines[n] = cells.join('\t');
  }
  lines.swapItemsAt(1, 2);
  const QString edited = lines.join('\n');
  reject(QString(edited).replace(":two.txt", ":../outside"));
  reject(QString(edited).replace(":two.txt", ":one\\nnew.txt"));
  edit(edited);
  check(batch->property("canApply").toBool(), "candidate");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
  check(QGuiApplication::clipboard()->text() == edited, "edited clipboard");
  reject("incomplete");
  if (stale) {
    check(QFile::rename(source, "/work/original"), "move old");
    QFile other(source);
    check(other.open(QIODevice::WriteOnly | QIODevice::NewOnly) &&
              other.write("replacement") == 11,
          "replacement");
    other.close();
  }
  press("renameRawTable");
  press("pasteRenameSheet");
  check(QTest::qWaitFor([&] {
          return input->property("text") == edited &&
                 !batch->property("busy").toBool();
        }),
        "paste complete");
  check(QFile::exists(source) && !QFile::exists("/work/home/two.txt") &&
            !QFile::exists("/work/outside"),
        "no early mutation");
  if (stale) {
    check(!batch->property("canApply").toBool() &&
              !item("batchRenameApply")->isEnabled(),
          "stale blocked");
    fprintf(stderr, "PASS rename stale\n");
  } else {
    check(QTest::qWaitFor(idle), "preview restored");
    QSignalSpy rendered(w, &QQuickWindow::frameSwapped);
    w->update();
    check(rendered.wait(2000) && w->grabWindow().save("/work/sheet.png"),
          "preview frame");
    press("batchRenameApply");
    check(QTest::qWaitFor([&] {
            return !batch->property("busy").toBool() &&
                   QFile::exists("/work/home/two.txt");
          }),
          "commit");
    QFile a("/work/home/one\nnew.txt"), b("/work/home/two.txt");
    check(a.open(QIODevice::ReadOnly) && b.open(QIODevice::ReadOnly) &&
              a.readAll() == "first" && b.readAll() == "second" &&
              !QFile::exists(source),
          "byte mapping");
    fprintf(stderr, "PASS rename table\n");
  }
  qApp->quit();
  return;
}
