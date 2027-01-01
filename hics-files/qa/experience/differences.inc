const auto mode = qgetenv("CHECK_MODE");
if (mode == "update-text" || mode == "update-edits" || mode == "update-image" ||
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
    require(item("incomingLine1") && item("existingLine1") &&
                item("incomingLine1")->property("number").toInt() == 2 &&
                item("existingLine1")->property("number").toInt() == 0 &&
                item("existingLine2")->property("number").toInt() == 2,
            "independent numbering after deletion");
  } else if (mode == "update-edits") {
    auto left = item("incomingLine1");
    auto right = item("existingLine1");
    require(left && right && left->property("changed").toBool() &&
                right->property("changed").toBool() &&
                left->property("color") != right->property("color") &&
                left->mapToScene(QPointF()).y() == right->mapToScene(QPointF()).y(),
            "aligned colored replacements");
    auto rendered = [](QQuickItem *cell) {
      QString text;
      for (auto *child : cell->childItems())
        text += child->property("text").toString();
      return text;
    };
    require(rendered(left).contains("<b><u>21</u></b>") &&
                rendered(right).contains("<b><u>35</u></b>") &&
                item("incomingLine3") && !rendered(item("incomingLine3")).contains("<img"),
            "inline changes and escaped markup");
    click("nextDifference");
    require(preview->property("change").toInt() == 0, "first edit");
    click("nextDifference");
    require(preview->property("change").toInt() == 1, "second edit");
    click("previousDifference");
    require(preview->property("change").toInt() == 0, "previous edit");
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
    auto facts = item("imageFacts")->property("text").toString();
    require(facts.contains("32 × 32") && facts.contains("80 × 80") &&
                !facts.contains("undefined"), "preview facts");
    auto adjust = [&](QString name, double position) {
      auto slider = item(name);
      require(slider, "slider visible");
      QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                        slider->mapToScene(QPointF(slider->width() * position,
                                                   slider->height() / 2)).toPoint());
      frame();
    };
    adjust("imageMix", 0.3);
    auto mixed = pixel();
    require(mixed.red() > 150 && mixed.blue() > 30 && mixed.blue() < 100,
            "adjusted overlay");
    click("showSplit");
    frame();
    auto sample = [&](double x, double y) {
      auto view = item("imageViewport");
      auto pt = view->mapToScene(QPointF(view->width() / 2 + (x - 0.5) * view->height(),
                                         y * view->height()));
      auto image = w->grabWindow();
      return image.pixelColor((pt * image.devicePixelRatio()).toPoint());
    };
    require(sample(0.3, 0.5).red() > 250 && sample(0.7, 0.5).blue() > 250,
            "split pixels");
    adjust("imageMix", 0.6);
    require(sample(0.55, 0.5).red() > 250, "divider moved");
    adjust("imageZoom", 0.4);
    require(preview->property("zoom").toDouble() > 1.5 &&
                item("incomingPreview")->width() == item("existingPreview")->width() &&
                item("incomingPreview")->width() > item("imageViewport")->width() * 1.5,
            "zoom both previews");
    require(w->grabWindow().save("/work/split.png"), "split frame");
    auto zoom = item("imageZoom");
    zoom->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Home);
    wait([&] { return preview->property("zoom").toDouble() == 1; }, "reset zoom");
    click("showDelta");
    wait([&] { return item("differencePreview") &&
                      item("differencePreview")->property("status").toInt() == 1; },
         "difference texture");
    frame();
    auto common = sample(0.2, 0.2);
    auto missing = sample(0.8, 0.8);
    require(common.red() > 250 && common.blue() > 250 && common.green() < 5 &&
                missing.red() > 250 && missing.blue() > 250 && missing.green() > 250,
            "absolute channel differences and missing extent");
    require(w->grabWindow().save("/work/delta.png"), "delta frame");
    click("showOverlay");
    require(overlay(), "overlay after difference");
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
  if (mode == "update-image") {
    auto mix = item("imageMix");
    auto zoom = item("imageZoom");
    require(mix && zoom && item("imageMixValue") && item("imageZoomValue"),
            "slider captions");
    auto bounds = [](QQuickItem *control) {
      return control->mapRectToScene(control->boundingRect());
    };
    require(bounds(mix).right() < bounds(zoom).left() &&
                bounds(mix).contains(bounds(item("imageMixValue"))) &&
                bounds(zoom).contains(bounds(item("imageZoomValue"))) &&
                mix->property("availableHeight").toReal() >= 44 &&
                zoom->property("availableHeight").toReal() >= 44 &&
                item("imageMixValue")->property("text").toString() == "50%" &&
                item("imageZoomValue")->property("text").toString() == "100%",
            "distinct slider areas and values");
    mix->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Right);
    frame();
    require(preview->property("blend").toDouble() > 0.5 &&
                preview->property("zoom").toDouble() == 1,
            "keyboard adjusts only focused slider");
    click("closeDifferences");
  }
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
