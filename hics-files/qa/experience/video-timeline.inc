if (qgetenv("FOOTER_MODE") == "timeline") {
  auto *folder = w->findChild<QObject *>("folderModel");
  auto *timeline = item("videoTimeline");
  auto *still = item("videoStill");
  auto *model = w->findChild<QObject *>("videoStillModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      qWarning() << why << model->property("requestedUri") << model->property("errorCode")
                 << model->property("kind") << timeline->property("durationMs") << timeline->property("fraction")
                 << timeline->property("observing") << item("videoClock")->property("text");
      w->grabWindow().save("/work/failure.png");
    }
    check(ok,why);
  };
  require(QTest::qWaitFor([&] { return folder->property("count").toInt() == 1 &&
      !folder->property("busy").toBool() && w->isActive(); }), "folder ready");
  QTest::keyClick(w,Qt::Key_Home);
  frame();
  QTest::keyClick(w,Qt::Key_Space);
  require(QTest::qWaitFor([&] { return timeline->isVisible() &&
            timeline->property("durationMs").toInt()==9000; },10000), "video duration");
  frame();
  const auto box = rect(timeline);
  auto move = [&](double ratio) {
    QTest::mouseMove(w,QPoint(qRound(box.left()+box.width()*ratio),qRound(box.center().y())));
  };
  auto sample = [&](double ratio, int channel, QString stamp) {
    move(ratio);
    require(QTest::qWaitFor([&] {
      return still->isVisible() && !model->property("busy").toBool() &&
             item("videoClock")->property("text").toString() == stamp + " / 00:09";
    },4000), "frame ready at requested time");
    frame();
    const auto shot = w->grabWindow();
    const auto pixel = shot.pixelColor((rect(still).center()*shot.devicePixelRatio()).toPoint());
    shot.save("/work/position"+QString::number(channel)+".png");
    const int rgb[] = {pixel.red(),pixel.green(),pixel.blue()};
    require(rgb[channel]>230 && rgb[(channel+1)%3]<20 && rgb[(channel+2)%3]<20, "video color");
  };
  sample(0.15,0,"00:01");
  sample(0.5,1,"00:04");
  sample(0.85,2,"00:07");
  move(0.4);
  require(QTest::qWaitFor([&] {return model->property("busy").toBool();},3000), "worker started");
  QTest::mouseMove(w,QPoint(3,3));
  require(QTest::qWaitFor([&] {return !model->property("busy").toBool() && !still->isVisible();}), "leave cancels");
  sample(0.15,0,"00:01");
  require(QMetaObject::invokeMethod(model,"inspectVideoPosition",Q_ARG(QString,QString("file:///work/linked.mp4")),
          Q_ARG(int,5000)), "link probe");
  require(QTest::qWaitFor([&] {return !model->property("busy").toBool() &&
        !model->property("errorCode").toString().isEmpty() && !still->isVisible();}), "refuse symlink");
  QTest::keyClick(w, Qt::Key_Escape);
  fprintf(stderr,"PASS footer timeline RGB duration cancel link\n");
  qApp->quit();
  return;
}
