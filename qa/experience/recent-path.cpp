#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>

// Repeater delegates belong to the visual menu tree, which can differ from
// QObject ownership when Qt reparents a popup to the window overlay.
static QQuickItem *entryNamed(QQuickItem *item, const QString &name) {
  if (!item || !item->isVisible())
    return nullptr;
  if (item->objectName() == name)
    return item;
  for (auto *child : item->childItems())
    if (auto *match = entryNamed(child, name))
      return match;
  return nullptr;
}
static void probe(QQuickWindow *w, QQuickItem *view) {
  auto *input = w->findChild<QQuickItem *>("searchQuery");
  auto *list = w->findChild<QQuickItem *>("searchResults");
  auto *dialog = w->findChild<QObject *>("searchDialog");
  auto *recent = entryNamed(w->contentItem(), "recentButton");
  if (!input || !list || !dialog || !recent)
    qFatal("Missing recent controls");
  auto count = [&] { return list->property("count").toInt(); };
  auto index = [&] { return list->property("currentIndex").toInt(); };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 4000)) {
      qCritical() << "FAIL" << label << w->activeFocusItem()
                  << input->property("text") << count() << index();
      std::exit(1);
    }
  };
  auto commit = [&](QString text) {
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ev;
    ev.setCommitString(text);
    QCoreApplication::sendEvent(w, &ev);
  };
  QTest::mouseClick(
      w, Qt::LeftButton, Qt::NoModifier,
      recent->mapToScene(recent->boundingRect().center()).toPoint());
  wait(
      [&] {
        return dialog->property("opened").toBool() && count() == 3 &&
               input->hasActiveFocus();
      },
      "open");
  QInputMethodEvent preedit(QStringLiteral("Раб"), {});
  QCoreApplication::sendEvent(w, &preedit);
  wait(
      [&] {
        return input->property("inputMethodComposing").toBool() && count() == 3;
      },
      "preedit");
  QInputMethodEvent ime;
  ime.setCommitString(QStringLiteral("работа"));
  QCoreApplication::sendEvent(w, &ime);
  auto marked = [&](QString name) {
    auto *parent = entryNamed(list, name);
    return count() == 1 && index() == 0 && parent &&
           parent->property("text").toString().contains("<b><u>Работа</u></b>");
  };
  wait([&] { return marked("parentColumn"); }, "wide parent");
  w->setWidth(660);
  wait([&] { return marked("stackedParent"); }, "stacked parent");
  if (!w->grabWindow().save("/work/match.png"))
    std::exit(1);
  for (auto term : {"secret", "file:///", "report.*", "[", "%D0"}) {
    commit(term);
    wait([&] { return count() == 0 && index() == -1; }, "no match");
    QTest::keyClick(w, Qt::Key_Return);
    if (!dialog->property("resolvingUri").toString().isEmpty())
      qFatal("Invisible pick");
  }
  commit("missing");
  wait([&] { return count() == 1 && index() == 0; }, "missing");
  QTest::keyClick(w, Qt::Key_Return);
  wait(
      [&] {
        return dialog->property("unavailableCount").toInt() == 1 &&
               count() == 1 && index() == 0 &&
               entryNamed(list, "recentRetry-0");
      },
      "unavailable");
  commit("report");
  wait([&] { return count() == 2 && index() == 0; }, "two reports");
  auto background = [&](const char *name) {
    auto *row = entryNamed(list, name);
    auto *bg = row ? row->property("background").value<QObject *>() : nullptr;
    return bg ? bg->property("color").value<QColor>() : QColor();
  };
  QQmlExpression token(qmlContext(list), list, "Theme.primaryContainer");
  const auto selection = token.evaluate().value<QColor>();
  wait(
      [&] {
        return selection.isValid() &&
               background("searchResult-0") == selection &&
               background("searchResult-1") != selection;
      },
      "initial highlight");
  QTest::keyClick(w, Qt::Key_Down);
  wait(
      [&] {
        return index() == 1 && input->hasActiveFocus() &&
               background("searchResult-1") == selection &&
               background("searchResult-0") != selection;
      },
      "second highlight");
  if (!w->grabWindow().save("/work/selected.png"))
    std::exit(1);
  QTest::keyClick(w, Qt::Key_Return);
  auto expected = QUrl::fromLocalFile("/work/home/Работа/report.txt")
                      .toString(QUrl::FullyEncoded);
  wait(
      [&] {
        return !dialog->property("visible").toBool() &&
               view->property("activeDirectoryModel")
                       .value<QObject *>()
                       ->property("selectionLeadUri") == expected;
      },
      "reveal selected");
  fprintf(stderr,
          "PASS recent path IME wide stacked literal missing selected\n");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
