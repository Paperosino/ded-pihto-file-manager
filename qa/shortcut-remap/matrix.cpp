// Exercise the live registry and focused file gestures with an isolated
// profile.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

template <class... Args>
[[noreturn]] static void failMatrix(const char *msg, Args... args) {
  fprintf(stderr, msg, args...);
  fputc(10, stderr);
  exit(1);
}
static void checkBindings() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int step = 0;
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *editor = w->findChild<QObject *>("keyEditor");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (!editor || !model || model->property("busy").toBool() ||
          model->rowCount() != 2)
        continue;
      if (!step) {
        QQmlExpression expr(qmlContext(editor), editor, QStringLiteral(R"JS(
                    (function() {
                        const profile = bindings => ({version:1, scheme:"default", bindings});
                        const rows = entries.filter(a => a.defaults && a.defaults.length);
                        if (rows.length < 55 || rows.some(a => !a.binding))
                            return "uneditable default";
                        for (const row of rows) {
                            const bindings = {};
                            bindings[row.binding] = ["Ctrl+Alt+F29"];
                            const reason = issue(profile(bindings));
                            if (reason) return row.code + ": " + reason;
                            bindings[row.binding] = [];
                            if (issue(profile(bindings))) return "cannot clear " + row.code;
                        }
                        for (const scheme of schemes) {
                            const reason = issue({version:1,scheme,bindings:{}});
                            if (reason) return scheme + ": " + reason;
                        }
                        if (!issue(profile({hidden:["ctrl+l"]}))) return "case alias";
                        if (!issue(profile({hidden:["Alt+Return"]}))) return "return alias";
                        if (!issue(profile({hidden:["Ctrl+K, Ctrl+U"]}))) return "chord chain";
                        if (!issue(profile({hidden:["Tab"]}))) return "focus key";
                        if (!issue(profile({hidden:["Ctrl+Alt+J"],all:["Alt+Ctrl+J"]}))) return "modifier alias";
                        return "ok";
                    })()
                )JS"));
        const auto result = expr.evaluate().toString();
        if (expr.hasError() || result != "ok")
          failMatrix("Shortcut matrix %s %s",
                     qPrintable(expr.error().toString()), qPrintable(result));
        w->requestActivate();
      } else if (step == 1) {
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
      } else if (step == 2) {
        if (model->rowCount() != 2 || w->property("activeFileView")
                                          .value<QObject *>()
                                          ->property("selectionCount")
                                          .toInt())
          failMatrix("Retired Ctrl+A still selects");
        QTest::keyClick(w, Qt::Key_J, Qt::ControlModifier | Qt::AltModifier);
      } else {
        if (w->property("activeFileView")
                .value<QObject *>()
                ->property("selectionCount")
                .toInt() != 2)
          failMatrix("Custom Select All failed");
        fprintf(stderr, "matrix complete\n");
        qApp->quit();
      }
      ++step;
      return;
    }
  });
  timer->start(200);
}
Q_COREAPP_STARTUP_FUNCTION(checkBindings)
