if (qgetenv("FOOTER_MODE").startsWith("aes-")) {
  auto *folder = w->findChild<QObject *>("folderModel");
  auto *dialog = w->findChild<QObject *>("tarDialog");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  check(folder && dialog && registry, "archive controls");
  auto wait = [&](auto fn,const char *label) {
    if (!QTest::qWaitFor(fn,12000)) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << label << dialog->property("summary") << dialog->property("notice");
      std::exit(1);
    }
    frame();
  };
  wait([&]{return folder->property("count").toInt()==1 && !folder->property("busy").toBool();},"fixture");
  QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
  wait([&]{return folder->property("selectedCount").toInt()==1;},"selection");
  check(QMetaObject::invokeMethod(registry,"dispatch",Q_ARG(QVariant,QString("createAesZip"))),"dispatch");
  wait([&]{return dialog->property("opened").toBool() &&
    dialog->property("summary").toString()=="3:4096";},"preview");
  auto confirm = item("tarConfirm");
  check(!confirm->isEnabled() && dialog->property("compression").toInt()==6,"defaults");
  const bool store = qgetenv("FOOTER_MODE")=="aes-store";
  for(int n=0;n<(store?6:3);++n) click(item(store?"aesLower":"aesHigher"));
  check(dialog->property("compression").toInt()==(store?0:9),"compression");
  for(auto name:{"aesPassword","aesConfirmPassword"}) {
    click(item(name));
    for(char c:QByteArray("fixture")) QTest::keyClick(w,c);
  }
  wait([&]{return confirm->isEnabled();},"confirm");
  check(w->grabWindow().save("/work/options.png"),"capture");
  click(confirm);
  wait([&]{return !dialog->property("running").toBool() && QFile::exists("/work/home/Project.zip");},"create");
  fprintf(stderr,"PASS footer AES preview and creation store=%d\n",store);
  qApp->quit();
  return;
}
