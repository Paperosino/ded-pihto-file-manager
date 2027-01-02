#include <QDir>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static QQuickItem *findItem(QQuickItem *item, const QString &name) {
  if (!item->isVisible())
    return nullptr;
  if (item->objectName() == name)
    return item;
  for (auto *child : item->childItems())
    if (auto *hit = findItem(child, name))
      return hit;
  return nullptr;
}

// Only synthetic, non-secret test input. Never type it into another control.
static void typeMasked(QQuickWindow *w, QQuickItem *field, bool wrong) {
  if (!field || field->property("echoMode").toInt() != 2 ||
      field->property("passwordMaskDelay").toInt() != 0)
    std::exit(41);
  if (!field->property("text").toString().isEmpty())
    std::exit(50);
  if (field->objectName() == "archivePassword") {
    if (w->activeFocusItem() != field)
      std::exit(42);
    const bool undo = field->property("canUndo").toBool();
    QTest::keyClick(w, Qt::Key_Z, Qt::ControlModifier);
    if (!field->property("text").toString().isEmpty())
      std::exit(51);
    if (undo)
      std::exit(52);
  }
  const QByteArray input(wrong ? "btxwzfykqevh" : "jxvrcmpkvswf");
  for (char key : input) {
    if (w->activeFocusItem() != field)
      std::exit(42);
    QTest::keyClick(w, key);
  }
  const auto mask = field->property("passwordCharacter").toString();
  if (mask.size() != 1 ||
      field->property("displayText").toString() !=
          QString(input.size(), mask.at(0)) ||
      field->property("text").toByteArray() != input)
    std::exit(43);
}

static void run() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int stage = 0;
    static const bool create = qEnvironmentVariable("CASE") == "create";
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QObject *>("folderModel");
      if (!m || m->property("busy").toBool() ||
          !m->property("totalCount").toInt())
        continue;
      auto *root = w->contentItem();
      const auto click = [&](QString name) {
        auto *b = findItem(root, name);
        if (!b || !b->isEnabled() || b->width() < 1 || b->height() < 1)
          return false;
        auto rect = b->mapRectToScene(b->boundingRect());
        if (!QRectF(0, 0, w->width(), w->height()).contains(rect))
          std::exit(44);
        auto pt = rect.center().toPoint();
        QTest::mouseMove(w, pt);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, pt);
        return true;
      };
      const auto save = [&](QString name) {
        if (!w->grabWindow().save("/work/" + name + ".png"))
          std::exit(45);
      };
      if (stage == 0) {
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        ++stage;
      } else if (stage == 1) {
        if (m->property("selectedCount").toInt() == (create ? 2 : 1) &&
            click("selectionButton"))
          ++stage;
      } else if (stage == 2) {
        if (click(create ? "createAesZipAction" : "extractHereAction"))
          ++stage;
      } else if (create) {
        auto *dialog = w->findChild<QObject *>("tarDialog");
        if (!dialog)
          return;
        if (stage == 7) {
          if (dialog->property("running").toBool() ||
              !findItem(root, "tarNotice"))
            return;
          if (QDir::current().entryList({"*.zip"}, QDir::Files).size() != 1)
            std::exit(46);
          qApp->quit();
          return;
        }
        if (!dialog->property("opened").toBool())
          return;
        if (stage < 6) {
          auto name = stage == 3 ? "aesPassword" : "aesConfirmPassword";
          auto *confirm = findItem(root, "tarConfirm");
          if (!confirm || confirm->isEnabled())
            std::exit(47);
          if (stage == 5) {
            save("mismatch");
            if (w->activeFocusItem() != findItem(root, name))
              std::exit(42);
            QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
            QTest::keyClick(w, Qt::Key_Backspace);
          } else if (!click(name)) {
            return;
          }
          typeMasked(w, findItem(root, name), stage == 4);
        } else {
          save("create");
          if (!click("tarConfirm"))
            return;
        }
        ++stage;
      } else {
        auto *panel = findItem(root, "extractionPanel");
        auto *status = panel ? findItem(panel, "extractStatus") : nullptr;
        if (!status)
          return;
        const auto label = status->property("text").toString();
        auto *field = findItem(panel, "archivePassword");
        if (stage == 6) {
          if (label != "Распаковка завершена.")
            return;
          if (field || !QDir("bundle").exists())
            std::exit(48);
          save("done");
          qApp->quit();
          return;
        }
        if (stage == 5) {
          save("masked");
          if (click("archiveUnlock"))
            ++stage;
          return;
        }
        if (!field || !field->hasActiveFocus())
          return;
        if (label.contains("ZipCrypto") || QFile::exists("bundle") ||
            (stage == 3 && !label.contains("AES")) ||
            (stage == 4 && !label.startsWith("Неверный пароль")))
          std::exit(49);
        save(stage == 3 ? "challenge" : "retry");
        typeMasked(w, field, stage == 3);
        if (stage == 3)
          QTest::keyClick(w, Qt::Key_Return);
        ++stage;
      }
      fprintf(stderr, "AES GUI stage %d\n", stage);
      return;
    }
  });
  timer->start(200);
}
Q_COREAPP_STARTUP_FUNCTION(run)
