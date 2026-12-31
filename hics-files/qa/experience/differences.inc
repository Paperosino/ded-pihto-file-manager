const auto mode = qgetenv("CHECK_MODE");
if (mode == "update-text" || mode == "update-image" ||
    mode == "update-binary") {
  auto preview = w->findChild<QObject *>("conflictPreview");
  require(preview, "preview dialog");
  click("viewDifferences");
  wait(
      [&] {
        return preview->property("visible").toBool() &&
               !preview->property("loading").toBool();
      },
      "preview finished");
  frame();
  if (mode == "update-text") {
    auto lines = preview->property("lines").value<QJSValue>();
    require(preview->property("texts").toBool() &&
                lines.property("length").toInt() == 3 &&
                lines.property(1).property("mark").toString() == "−" &&
                lines.property(1).property("line").toString() ==
                    "<em>two</em>" &&
                lines.property(2).property("mark").toString() == " ",
            "text alignment");
  } else if (mode == "update-image") {
    wait(
        [&] {
          return preview->property("pictures").toBool() &&
                 item("incomingPreview") && item("existingPreview") &&
                 item("incomingPreview")->property("status").toInt() == 1 &&
                 item("existingPreview")->property("status").toInt() == 1;
        },
        "image pair");
    auto pixel = [&] {
      frame();
      auto pic = item("incomingPreview");
      auto pt = pic->mapRectToScene(pic->boundingRect()).center();
      auto screen = w->grabWindow();
      return screen.pixelColor((pt * screen.devicePixelRatio()).toPoint());
    };
    auto overlay = [&] {
      auto c = pixel();
      return c.red() > 110 && c.red() < 145 && c.green() < 5 &&
             c.blue() > 110 && c.blue() < 145;
    };
    require(overlay(), "red plus blue");
    click("showIncoming");
    require(pixel().red() > 250 && pixel().blue() < 5, "incoming only");
    click("showExisting");
    require(pixel().blue() > 250 && pixel().red() < 5, "existing only");
    click("showOverlay");
    require(overlay(), "overlay again");
  } else {
    require(!preview->property("texts").toBool() &&
                !preview->property("pictures").toBool() &&
                !preview->property("lines")
                     .value<QJSValue>()
                     .property("length")
                     .toInt(),
            "binary refused");
  }
  w->resize(640, 480);
  frame();
  require(w->grabWindow().save("/work/differences.png"), "differences image");
  if (mode == "update-image")
    click("closeDifferences");
  else
    QTest::keyClick(w, Qt::Key_Escape);
  wait([&] { return !preview->property("visible").toBool(); },
       "preview closed");
  frame();
  require(item("copyReplace") && item("copyReplace")->isEnabled() &&
              !job->property("busy").toBool() && data("change") == original &&
              untouched() && !QFile::exists("/work/right/added"),
          "conflict pending unchanged");
  w->resize(1160, 960);
  frame();
  for (int n = 0; n < 3; ++n) {
    auto opener = item("viewDifferences");
    require(opener && opener->isEnabled(), "still unresolved");
    opener->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
    wait([&] { return preview->property("visible").toBool(); }, "repeat open");
    frame();
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !preview->property("visible").toBool(); },
         "repeat escape");
    frame();
    require(item("copyReplace") && item("copyReplace")->isEnabled() &&
                data("change") == original && untouched() &&
                !QFile::exists("/work/right/added"),
            "repeat still pending");
  }
  fprintf(stderr, "PASS compare differences %s pending\n", mode.constData());
  qApp->quit();
  return;
}
