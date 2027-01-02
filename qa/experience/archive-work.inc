if (qgetenv("FOOTER_MODE").startsWith("zip-")) {
  const bool conflict = qgetenv("FOOTER_MODE") == "zip-conflict";
  auto *folder = w->findChild<QObject *>("folderModel");
  auto *dialog = w->findChild<QObject *>("archiveWork");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  check(folder && dialog && registry, "archive editor objects");
  auto wait = [&](auto fn,const char *label) {
    if (!QTest::qWaitFor(fn,8000)) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << label << folder->property("location") << folder->property("error")
                 << dialog->property("phase") << dialog->property("workingUri");
      std::exit(1);
    }
    frame();
  };
  auto find = [&](const QString &name) {
    std::function<QQuickItem*(QQuickItem*)> walk = [&](QQuickItem *node)->QQuickItem* {
      if (!node->isVisible()) return nullptr;
      if (node->objectName()==name) return node;
      for (auto *child : node->childItems()) if (auto *found=walk(child)) return found;
      return nullptr;
    };
    return walk(w->contentItem());
  };
  wait([&]{return folder->property("count").toInt()==1 && !folder->property("busy").toBool();},"fixture");
  QTest::keyClick(w,Qt::Key_Home);
  QTest::keyClick(w,Qt::Key_Return);
  wait([&]{return folder->property("location").toString().startsWith("archive://") &&
    folder->property("count").toInt()==1 && !folder->property("busy").toBool();},"entered archive");
  QTest::keyClick(w,Qt::Key_Home);
  frame();
  QVariant ok;
  check(QMetaObject::invokeMethod(registry,"dispatch",Q_RETURN_ARG(QVariant,ok),
          Q_ARG(QVariant,QVariant("archiveEdit"))) && ok.toBool(), "archive edit action");
  wait([&]{return find("handler-fixture.desktop")!=nullptr;},"external handler");
  click(find("handler-fixture.desktop"));
  wait([&]{return QFile::exists("/work/edited") && find("archiveReviewChanges");},"external save");
  if (conflict) {
    click(find("archiveReviewChanges"));
  } else {
    QWindow editor;
    editor.show();
    editor.requestActivate();
    wait([&]{return !w->isActive();},"focus leaves file manager");
    w->requestActivate();
    wait([&]{return w->isActive();},"return to file manager");
  }
  wait([&]{return find("archiveAfter") && find("archiveBefore") &&
        find("archiveAfter")->property("text").toString()=="edited text" &&
        find("archiveBefore")->property("text").toString()=="original";},"change preview");
  check(find("archiveWorkingNotice"), "working copy notice remains visible");
  check(w->grabWindow().save("/work/review.png"),"capture");
  if (conflict) {
    check(!find("archiveCommitEdit") && find("archiveSaveCopy"),"conflict blocks replacement");
    click(find("archiveSaveCopy"));
    wait([&]{auto *button=find("archiveCopyConfirm");return button && button->isEnabled();},"choose export folder");
    click(find("archiveCopyConfirm"));
  } else {
    check(find("archiveCommitEdit"),"replacement offered");
    click(find("archiveCommitEdit"));
  }
  wait([&]{return !dialog->property("visible").toBool() &&
    dialog->property("phase").toString()==(conflict?"export":"commit");},"confirmed");
  fprintf(stderr,"PASS footer ZIP external rename review conflict=%d\n",conflict);
  qApp->quit();
  return;
}
