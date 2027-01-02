if (qgetenv("FOOTER_MODE").startsWith("unpack-")) {
  const bool invalid = qgetenv("FOOTER_MODE") == "unpack-invalid";
  const int count = invalid ? 5 : 4;
  const bool keep = qgetenv("FOOTER_MODE") == "unpack-keep";
  const bool race = qgetenv("FOOTER_MODE") == "unpack-race";
  auto *folder = w->findChild<QObject *>("folderModel");
  auto *dialog = w->findChild<QObject *>("batchExtraction");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  check(folder && dialog && registry, "batch objects");
  auto wait = [&](auto fn,const char *label) {
    if (!QTest::qWaitFor(fn,12000)) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << label << folder->property("location") << folder->property("error")
                 << dialog->property("phase") << dialog->property("validCount")
                 << dialog->property("saved") << dialog->property("failed");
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
  wait([&]{return folder->property("count").toInt()==count && !folder->property("busy").toBool();},"fixture");
  QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
  wait([&]{return folder->property("selectedCount").toInt()==count;},"all archives");
  QTest::keyClick(w,Qt::Key_E,Qt::ControlModifier|Qt::ShiftModifier);
  wait([&]{return dialog->property("opened").toBool() && dialog->property("phase").toString()=="ready" &&
    dialog->property("validCount").toInt()==4;},"full preflight");
  check(QDir("/work/home").entryList(QDir::Dirs|QDir::NoDotAndDotDot|QDir::Hidden).isEmpty(),"preflight touched disk");
  check(find("batchOmitRoot") && find("batchOmitRoot")->property("checked").toBool(),"flatten default");
  if (keep) click(find("batchOmitRoot"));
  if (invalid) {
    std::function<bool(QQuickItem*)> warning = [&](QQuickItem *node) {
      if (!node->isVisible()) return false;
      if (node->property("text").toString().startsWith("Нельзя распаковать: 1.")) return true;
      for (auto *child : node->childItems()) if (warning(child)) return true;
      return false;
    };
    check(warning(w->contentItem()) && dialog->property("failed").toInt()==1, "skipped archive warning");
  }
  QJsonObject plan;
  for (int i=0;i<count;i++) {
    auto *row=find("batchArchive"+QString::number(i));
    check(row,"row");
    click(row);
    auto *list=find("batchOutputPaths");
    auto *title=find("batchOutputFolder");
    check(list && title,"plan controls");
    const auto target=title->property("text").toString();
    if (invalid && row->property("text").toString().contains("zzz.zip")) {
      check(target.isEmpty() && !list->property("count").toInt(), "no destination for invalid archive");
      continue;
    }
    check(!plan.contains(target) && target.startsWith("/work/home/"),"unique destination");
    qInfo()<<i<<target;
    if (target.endsWith("/partial")) check(i>0 && i<3,"CRC failure must be inside batch");
    check(list->property("currentIndex").toInt() == 0, "start each archive at first output");
    list->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_End);
    check(list->property("currentIndex").toInt() == list->property("count").toInt() - 1,
          "last archive output");
    QJsonArray paths;
    for (int j=0;j<list->property("count").toInt();j++) {
      QString targetCopy;
      check(QMetaObject::invokeMethod(dialog,"pathAt",Q_RETURN_ARG(QString,targetCopy),Q_ARG(int,j)), "path lookup");
      paths.append(targetCopy);
    }
    plan.insert(target,paths);
  }
  QFile previewPlan("/work/plan.json");
  check(previewPlan.open(QIODevice::WriteOnly) && previewPlan.write(QJsonDocument(plan).toJson())>0,"save plan");
  previewPlan.close();
  w->grabWindow().save("/work/plan.png");
  if (race) {
    QFile marker("/work/home/mixed");
    check(marker.open(QIODevice::NewOnly|QIODevice::WriteOnly) && marker.write("keep")==4,"racing destination");
  }
  click(find("batchExtractConfirm"));
  wait([&]{return dialog->property("phase").toString()=="done" && dialog->property("saved").toInt()==(race?2:3)
    && dialog->property("failed").toInt()==((race || invalid)?2:1);},"batch totals");
  w->grabWindow().save("/work/result.png");
  click(find("batchExtractClose"));
  wait([&]{return !dialog->property("visible").toBool();},"close report");
  fprintf(stderr,"PASS footer unpack reviewed all rows keep=%d race=%d\n",keep,race);
  qApp->quit();
  return;
}
