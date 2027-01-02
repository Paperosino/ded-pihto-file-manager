#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <QDateTime>
#include <QImage>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>
#include <QMap>
#include <cstdio>
#include <cstdlib>
#include <sys/stat.h>
#include <sys/statvfs.h>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto item = [&](const char *name) { return w->findChild<QQuickItem *>(name); };
  auto field = [](QQuickItem *control, const char *property = "text") -> QString {
    if (!control || !control->isVisible() || control->width() <= 0 ||
        control->height() <= 0 || control->property("truncated").toBool())
      return {};
    return control->property(property).toString().simplified();
  };
  auto check = [&](bool ok, const char *step) {
    if (ok)
      return;
    fprintf(stderr, "FAIL %s rows=%d count=%d status=[%s|%s|%s] summary=%s facts=%s\n",
            step, model->rowCount(), model->property("selectedCount").toInt(),
            qPrintable(field(item("statusLabel"))), qPrintable(field(item("statusSelectionSize"))),
            qPrintable(field(item("statusFreeSpace"))), qPrintable(field(item("gallerySummary"), "value")),
            qPrintable(model->property("selectionFacts").toString()));
    std::exit(1);
  };
  auto expect = [&](auto predicate, const char *step) {
    check(QTest::qWaitFor(predicate, 8000), step);
  };
  const int uri = model->roleNames().key("entryUri", -1);
  const int selected = model->roleNames().key("isSelected", -1);
  check(uri >= 0 && selected >= 0, "model roles");
  QMap<QString, qint64> sizes;
  qint64 first = 0, last = 0, total = 0;
  const QStringList extensions{"txt", "html", "json"};
  for (int i = 0; i < 12; ++i) {
    const auto path = QString("/work/home/%1.%2").arg(i, 2, 10, QChar('0')).arg(extensions[i % 3]);
    struct stat s {};
    check(::stat(qPrintable(path), &s) == 0 && S_ISREG(s.st_mode), "fixture stat");
    sizes.insert(path, s.st_size);
    total += s.st_size;
    if (!i || s.st_mtime < first)
      first = s.st_mtime;
    if (!i || s.st_mtime > last)
      last = s.st_mtime;
  }
  expect([&] {
    auto *view = item("folderView");
    return view && view->hasActiveFocus() && !model->property("sorting").toBool() &&
           model->rowCount() == 12 && !model->property("refreshing").toBool();
  }, "initial view");
  QTest::keyClick(w, Qt::Key_Home);
  expect([&] { return item("folderView")->property("currentIndex").toInt() == 0; }, "Home");
  QStringList paths;
  for (int i = 0; i < 12; ++i) {
    const auto path = model->index(i, 0).data(uri).toUrl().toLocalFile();
    check(sizes.contains(path) && !paths.contains(path), "fixture membership");
    paths << path;
  }
  auto selection = [&](int count) {
    qint64 sum = 0;
    for (int i = 0; i < count; ++i)
      sum += sizes.value(paths[i]);
    expect([&] {
      if (model->rowCount() != 12 || model->property("selectedCount").toInt() != count ||
          model->property("selectedSizeBytes").toString() != QString::number(sum))
        return false;
      for (int i = 0; i < 12; ++i) {
        const auto row = model->index(i, 0);
        if (row.data(uri).toUrl().toLocalFile() != paths[i] || row.data(selected).toBool() != (i < count))
          return false;
      }
      return true;
    }, "selected rows and bytes");
    return sum;
  };
  QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier | Qt::ShiftModifier);
  QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier);
  selection(1);
  QTest::keyClick(w, Qt::Key_Down, Qt::ShiftModifier);
  selection(2);
  QTest::keyClick(w, Qt::Key_Down, Qt::ShiftModifier);
  const auto three = selection(3);
  const QLocale locale("en_US");
  expect([&] {
    struct statvfs fs {};
    if (::statvfs("/work/home", &fs))
      return false;
    const auto available = locale.formattedDataSize(fs.f_bavail * fs.f_frsize, 2, QLocale::DataSizeSIFormat);
    const auto status = field(item("statusLabel"));
    return (status == "Selected: 3 of 12" || status == "Selected: 3 of 12 · auto-refresh by polling") &&
           field(item("statusSelectionSize")) == QString("Selection size: %1 B").arg(three) &&
           field(item("statusFreeSpace")) == "Available ≈ " + available.simplified();
  }, "three-file status and statvfs");
  check(w->grabWindow().save("/work/three.png"), "status frame");

  const auto mimeRole = model->roleNames().key("mime", -1);
  check(mimeRole >= 0, "mime role");
  expect([&] {
    for (int i = 0; i < 12; ++i) {
      const auto expected = paths[i].endsWith(".txt") ? "text/plain" :
                            paths[i].endsWith(".html") ? "text/html" : "application/json";
      if (model->index(i, 0).data(mimeRole).toString() != expected)
        return false;
    }
    return true;
  }, "fixture MIME types");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  selection(12);
  QTest::keyClick(w, Qt::Key_5, Qt::ControlModifier);
  const QString types = "application/json, text/html, text/plain";
  auto date = [&](qint64 seconds) {
    return locale.toString(QDateTime::fromSecsSinceEpoch(seconds).date(), QLocale::ShortFormat);
  };
  const auto range = date(first) + " – " + date(last);
  expect([&] {
    auto *summary = item("gallerySummary");
    if (field(summary, "value") != QString("Selected: 12 · %1 B").arg(total))
      return false;
    const auto facts = QJsonDocument::fromJson(model->property("selectionFacts").toString().toUtf8()).object();
    bool mime = false, dates = false;
    for (auto *child : summary->parentItem()->childItems()) {
      if (field(child, "label") == "File types")
        mime = field(child, "value") == types;
      if (field(child, "label") == "Modified")
        dates = field(child, "value") == range;
    }
    return mime && dates && facts["Count"].toString() == "12" &&
           facts["Size"].toString() == QString::number(total) && facts["Types"].toString() == types &&
           facts["Earliest"].toString() == QString::number(first) &&
           facts["Latest"].toString() == QString::number(last);
  }, "gallery fields and facts");
  selection(12);
  check(w->grabWindow().save("/work/inspector.png"), "gallery frame");
  fprintf(stderr, "PASS inspection-keys three=%lld total=%lld types=%s dates=%s\n",
          three, total, qPrintable(types), qPrintable(range));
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
