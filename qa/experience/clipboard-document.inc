if (qgetenv("FOOTER_MODE") == "document") {
  auto *dialog = w->findChild<QObject *>("clipboardDocumentDialog");
  auto *format = item("documentFormat");
  auto *name = item("clipboardDocumentName");
  auto *save = item("clipboardDocumentSave");
  auto *board = QGuiApplication::clipboard();
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      fprintf(stderr, "format=%s focus=%d mime=%s error=%s\n", qPrintable(format->property("text").toString()),
              w->isActive(), qPrintable(board->mimeData() ? board->mimeData()->formats().join(",") : QString()),
              qPrintable(w->findChild<QObject *>("folderModel")->property("creationError").toString()));
      w->grabWindow().save("/work/failure.png");
    }
    check(ok,why);
  };
  require(dialog && QGuiApplication::platformName() == "wayland", "native DPFM");
  auto peer = [&](bool pig, QByteArray bytes) {
    QProcess process;
    auto env = QProcessEnvironment::systemEnvironment();
    env.remove("LD_LIBRARY_PATH");
    env.remove("QT_QPA_PLATFORM_PLUGIN_PATH");
    env.remove("LD_PRELOAD");
    if (pig) env.insert("LD_PRELOAD","/work/pig-copy.so");
    process.setProcessEnvironment(env);
    QSignalSpy changed(board,&QClipboard::dataChanged);
    process.start(pig ? "/pig-stump" : "/usr/bin/wl-copy",
                  pig ? QStringList{"/work/original.png"} : QStringList{"--type","text/plain;charset=utf-8"});
    if (!pig) {
      process.write(bytes);
      process.closeWriteChannel();
    }
    require(QTest::qWaitFor([&] { return process.state() == QProcess::NotRunning; },20000),"peer timeout");
    auto log = process.readAllStandardError();
    fprintf(stderr,"%s",log.constData());
    require(process.exitStatus() == QProcess::NormalExit && !process.exitCode() &&
            (!pig || log.contains("PASS Pig Stump Copy")), "peer published");
    require(QTest::qWaitFor([&] {
      const auto *source = board->mimeData();
      return changed.count() && w->isActive() && source &&
             (pig ? source->hasFormat("image/png") : source->hasText());
    }),"clipboard handoff");
  };
  auto openDoc = [&](QString kind) {
    auto *registry = w->findChild<QObject *>("actionRegistry");
    QVariant dispatched;
    require(QMetaObject::invokeMethod(registry,"dispatch",Q_RETURN_ARG(QVariant,dispatched),
                                      Q_ARG(QVariant,QString("clipboardDocument"))) &&
            dispatched.toBool(), "document action");
    require(QTest::qWaitFor([&] {
      return dialog->property("opened").toBool() && save->isEnabled() &&
             format->property("text").toString().contains(kind);
    },7000), "format before save");
    frame();
  };
  auto complete = [&] {
    click(save);
    require(QTest::qWaitFor([&] {return !dialog->property("visible").toBool();},15000), "commit");
    auto *model = w->findChild<QObject *>("folderModel");
    require(QTest::qWaitFor([&]{return !model->property("busy").toBool() && !model->property("refreshing").toBool();}),"refresh");
    frame();
  };
  const QByteArray text = QString("Пень свинявый 🌲\n").toUtf8() + QByteArray(20000,'x');
  peer(false,text);
  openDoc("UTF-8");
  name->setProperty("text","текст.txt");
  require(!QFile::exists("/work/home/текст.txt") && w->grabWindow().save("/work/utf.png"), "text preview");
  click(item("clipboardReadAgain"));
  require(QTest::qWaitFor([&] { return name->hasActiveFocus() &&
          name->property("text") == "текст.txt" &&
          name->property("selectedText") == "текст"; }), "retain clipboard file stem");
  peer(false,"replacement");
  complete();
  QFile result("/work/home/текст.txt");
  require(result.open(QIODevice::ReadOnly) && result.readAll()==text, "frozen utf8");
  openDoc("UTF-8");
  name->setProperty("text","текст.txt");
  click(save);
  require(QTest::qWaitFor([&] {return !dialog->property("saving").toBool() &&
          w->findChild<QObject *>("folderModel")->property("creationError").toString().size()>0;}),
          "reject collision");
  require(result.seek(0) && result.readAll()==text, "no overwrite");
  QTest::keyClick(w,Qt::Key_Escape);
  require(QTest::qWaitFor([&]{return !dialog->property("visible").toBool();}),"dismiss");
  QImage original(192,96,QImage::Format_ARGB32);
  original.fill(QColor(48,96,144));
  original.setPixelColor(17,11,QColor(200,40,90,128));
  require(original.save("/work/original.png"), "image fixture");
  peer(true,{});
  QProcess reference;
  auto env = QProcessEnvironment::systemEnvironment();
  env.remove("LD_PRELOAD");
  env.remove("LD_LIBRARY_PATH");
  reference.setProcessEnvironment(env);
  reference.start("/usr/bin/wl-paste", {"--no-newline", "--type", "image/png"});
  require(QTest::qWaitFor([&] { return reference.state() == QProcess::NotRunning; }) &&
          !reference.exitCode(), "read independent clipboard reference");
  auto offered = reference.readAllStandardOutput();
  auto decoded = QImage::fromData(offered, "PNG");
  require(decoded.size() == original.size() &&
          decoded.convertToFormat(QImage::Format_ARGB32_Premultiplied) ==
          original.convertToFormat(QImage::Format_ARGB32_Premultiplied), "Pig Stump rendered pixels");
  fprintf(stderr,"Pig Stump PNG bytes=%lld red before=%d offered=%d\n",
          static_cast<long long>(offered.size()),original.pixelColor(17,11).red(),decoded.pixelColor(17,11).red());
  openDoc("PNG");
  name->setProperty("text","рисунок.png");
  require(!QFile::exists("/work/home/рисунок.png") && w->grabWindow().save("/work/png.png"), "png preview");
  complete();
  QImage saved("/work/home/рисунок.png");
  QFile output("/work/home/рисунок.png");
  require(output.open(QIODevice::ReadOnly) && output.readAll() == offered, "identical offered PNG bytes");
  require(saved.size()==original.size() && saved.convertToFormat(QImage::Format_ARGB32)==
          decoded.convertToFormat(QImage::Format_ARGB32),
          "identical PNG pixels");
  for (const auto &bad : {QByteArray::fromHex("fffe"), QByteArray(32 * 1024 * 1024 + 1, 'z')}) {
    peer(false,bad);
    auto *registry = w->findChild<QObject *>("actionRegistry");
    require(QMetaObject::invokeMethod(registry,"dispatch",Q_ARG(QVariant,QString("clipboardDocument"))),
            "invalid data action");
    const auto expected = bad.size() == 2 ? "invalid" : "large";
    require(QTest::qWaitFor([&] {
      auto *reader = dialog->property("reader").value<QObject *>();
      return dialog->property("opened").toBool() && reader && reader->property("state").toString() == expected;
    },7000), expected);
    require(!save->isEnabled(), "no partial save");
    QTest::keyClick(w,Qt::Key_Escape);
    require(QTest::qWaitFor([&]{return !dialog->property("visible").toBool();}),"dismiss rejected");
  }
  fprintf(stderr,"PASS footer document frozen utf8 collision Pig Stump PNG invalid oversized\n");
  qApp->quit();
  return;
}
