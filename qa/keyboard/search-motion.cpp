// HM-DPF-005. Intercept delivery to SearchModel, never replace the reply.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <functional>

struct Delivery final : QObject {
  std::function<void()> before;
  int messages = 0;
  bool eventFilter(QObject *sender, QEvent *event) override {
    if (event->type() == QEvent::MetaCall &&
        sender->property("busy").toBool()) {
      ++messages;
      if (before)
        std::exchange(before, {})();
    }
    return false;
  }
};

static void run(QQuickWindow *w, QAbstractItemModel *) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *dialog = w->findChild<QObject *>("searchDialog");
  auto *query = w->findChild<QQuickItem *>("searchQuery");
  auto *filters = w->findChild<QQuickItem *>("searchFilters");
  auto *rows = w->findChild<QQuickItem *>("searchResults");
  auto *search = w->findChild<QObject *>("indexedSearch");
  if (!view || !dialog || !rows || !filters || !query || !search)
    qFatal("missing UI");
  auto *hits = dialog->property("hitsMotion").value<QObject *>();
  auto *flow = dialog->property("filtersMotion").value<QObject *>();
  if (!hits || !flow)
    qFatal("no motion");
  Delivery delivery;
  search->installEventFilter(&delivery);
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto busy = [&] { return search->property("busy").toBool(); };
  auto count = [&] { return rows->property("count").toInt(); };
  auto wait = [&](auto check, const char *label) {
    if (QTest::qWaitFor(check, 8000))
      return;
    qCritical() << label << busy() << count() << delivery.messages
                << query->property("text") << w->activeFocusItem()
                << hits->property("value") << flow->property("value");
    w->grabWindow().save("/work/error.png");
    std::exit(1);
  };
  auto open = [&] {
    wait([&] { return view->hasActiveFocus(); }, "pane");
    key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
    wait(
        [&] {
          return query->hasActiveFocus() && filters->isVisible() &&
                 flow->property("value").toDouble() == 1;
        },
        "filters");
  };
  auto submit = [&] {
    for (char c : QByteArray("needle"))
      QTest::keyClick(w, c);
    key(Qt::Key_Return);
  };
  auto clear = [&] {
    key(Qt::Key_A, Qt::ControlModifier);
    key(Qt::Key_Backspace);
    if (busy() || count() || !query->property("text").toString().isEmpty())
      qFatal("clear failed");
  };
  auto result = [&] {
    wait(
        [&] {
          return !busy() && count() == 1 &&
                 hits->property("value").toDouble() == 1 &&
                 search->property("snapshot")
                     .toString()
                     .contains("file:///work/home/child/needle");
        },
        "result");
  };
  bool filtersMoving = false, hitsMoving = false;
  const auto watch = QObject::connect(w, &QQuickWindow::afterAnimating, w, [&] {
    auto between = [](QObject *channel) {
      const double value = channel->property("value").toDouble();
      return value > 0 && value < 1;
    };
    filtersMoving |= filters->isVisible() && between(flow);
    hitsMoving |= rows->isVisible() && count() == 1 && between(hits);
  });
  open();
  if (!w->grabWindow().save("/work/filters.png"))
    qFatal("frame");
  submit();
  result();
  if (!delivery.messages || !w->grabWindow().save("/work/results.png"))
    qFatal("control");
  clear();
  wait([&] { return hits->property("value").toDouble() == 0; }, "reset");
  for (bool close : {false, true}) {
    bool intercepted = false;
    QSignalSpy changes(rows, SIGNAL(countChanged()));
    QSignalSpy opened(dialog, SIGNAL(opened()));
    if (!changes.isValid() || !opened.isValid())
      qFatal("signals");
    delivery.before = [&] {
      clear();
      if (close)
        key(Qt::Key_Escape);
      intercepted = true;
    };
    submit();
    wait(
        [&] {
          return intercepted && (close ? !dialog->property("visible").toBool()
                                       : query->hasActiveFocus());
        },
        "queued");
    QCoreApplication::sendPostedEvents(search, QEvent::MetaCall);
    if (!changes.isEmpty() || !opened.isEmpty() || count() || busy() ||
        !search->property("snapshot").toString().isEmpty() ||
        hits->property("target").toDouble() != 0)
      qFatal("stale reply");
  }
  open();
  if (count())
    qFatal("leaked results");
  submit();
  result();
  QObject::disconnect(watch);
  if (!filtersMoving || !hitsMoving)
    qFatal("missing transition frames");
  search->removeEventFilter(&delivery);
  fprintf(stderr,
          "PASS search motion filters results clear queued close reopen\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
