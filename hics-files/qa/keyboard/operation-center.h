// HM-DPF-007. Keep the primary strict transfer paused throughout the other
// jobs.
#include <QQmlEngine>
#include <QQmlExpression>
#include <sys/stat.h>
static void exerciseCenter(QQuickWindow *w, auto wait, auto require, auto key,
                           auto open, QQuickItem *left, int total) {
  auto *center = w->findChild<QObject *>("operationCenter");
  require(center, "operation center");
  auto eval = [&](QString expression) {
    QQmlExpression code(QQmlEngine::contextForObject(center), center,
                        expression);
    auto value = code.evaluate();
    if (code.hasError())
      qFatal("%s", qPrintable(code.error().toString()));
    return value;
  };
  auto check = [&](const char *expr) {
    if (!QTest::qWaitFor([&] { return eval(expr).toBool(); }, 6000)) {
      qCritical() << expr
                  << eval(
                         "JSON.stringify(records.map(r=>[r.key,r.dialog."
                         "visible,r.dialog.reportJob.busy,r.dialog.report."
                         "phase,r.dialog.report.error,r.dialog.conflictsLeft,r."
                         "dialog.report.processed,r.dialog.report.failed]))");
      w->grabWindow().save("/work/failure.png");
      require(false, expr);
    }
  };
  auto status = [&](const char *name, const char *expected) {
    wait([&] {
      auto find = [&](auto &self, QQuickItem *root) -> bool {
        if (!root || !root->isVisible()) return false;
        if (root->objectName() == name)
          return root->property("text").toString().contains(expected);
        for (auto *child : root->childItems())
          if (self(self, child)) return true;
        return false;
      };
      return find(find, w->contentItem());
    }, name);
  };
  auto click = [&](QString name) {
    QQuickItem *button = nullptr;
    wait(
        [&] {
          auto find = [&](auto &self, QQuickItem *root) -> QQuickItem * {
            if (!root || !root->isVisible())
              return nullptr;
            if (root->objectName() == name)
              return root;
            for (auto *child : root->childItems())
              if (auto *hit = self(self, child))
                return hit;
            return nullptr;
          };
          button = find(find, w->contentItem());
          return button && button->isEnabled() && button->width() > 0;
        },
        qPrintable(name));
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        button->mapToScene(button->boundingRect().center()).toPoint());
  };
  auto dismiss = [&] {
    key(Qt::Key_Escape, Qt::NoModifier);
    check("!extraModal && !primary.visible && !visible");
  };
  check("stateText({phase:5,unconfirmed:true},false,false,false,0).includes('Check the destination')");
  check("stateText({phase:3,copied:2,failed:1},false,false,false,0).includes('Partial result')");
  check("stateText({phase:1},true,false,false,0).includes('Checking')");
  check("stateText({phase:6},false,false,false,0).includes('confirmation')");
  check("stateText({phase:2,currentStage:'finalizing'},true,false,false,0).includes('Finalizing')");
  click("copyMinimize");
  check("!primary.visible && primary.reportJob.busy && records.length===1");
  open(left, "/work/c", total);
  key(Qt::Key_A, Qt::ControlModifier);
  check("JSON.parse(pane.selectionSourcesJson()).length===768");
  auto start = [&](QString target, bool single = true) {
    eval(
        QString("startFor(pane, %1, '/work/%2')")
            .arg(single
                     ? "JSON.stringify(JSON.parse(pane.selectionSourcesJson())."
                       "slice(0,1))"
                     : "pane.selectionSourcesJson()",
                 target));
    check("records[records.length-1].dialog.opened");
  };
  start("conflict");
  check("lookup(2).conflictsLeft===1");
  dismiss();
  check("lookup(2).conflictsAtClose===1");
  start("denied");
  click("copyStart");
  check("lookup(4) && !lookup(4).reportJob.busy && (lookup(4).report.failed || "
        "lookup(4).report.phase===5)");
  dismiss();
  require(!QFile::exists("/work/denied/payload-0000.bin"), "denied published");
  click("operationIndicator");
  check("opened && selected===4");
  check("entrance.value===1");
  require(w->grabWindow().save("/work/failed.png"), "failure card");
  status("operationStatus4", "Task 4");
  status("operationDetails4", "Show details");
  click("operationDetails4");
  check("lookup(4).opened");
  require(chmod("/work/denied", 0755) == 0, "repair target");
  click("copyStart");
  check(
      "lookup(5) && !lookup(5).reportJob.busy && lookup(5).report.copied===1");
  require(!eval("dispatch(4,'dismiss')").toBool(), "stale ticket accepted");
  dismiss();
  start("blocked");
  click("copyStart");
  check("lookup(7) && !lookup(7).reportJob.busy && (lookup(7).report.failed || "
        "lookup(7).report.phase===5)");
  dismiss();
  start("other", false);
  click("copyStart");
  check("lookup(9) && lookup(9).reportJob.busy");
  click("copyMinimize");
  check("!extraModal");
  click("operationIndicator");
  check("opened && selected===9");
  check("lookup(9).report.processed > 0");
  require(w->grabWindow().save("/work/running.png"), "running card");
  click("operationPause9");
  check("lookup(9).report.pauseStatus==='paused'");
  click("operationExpand");
  check("expansion.value===1 && records.length===5");
  require(w->grabWindow().save("/work/center.png"), "center frame");
  require(eval("dispatch(9,'cancel')").toBool(), "cancel second");
  check("!lookup(9).reportJob.busy && lookup(9).report.phase===4");
  check("lookup(1)===primary && primary.report.pauseStatus==='paused' && "
        "lookup(2).conflictsAtClose===1 && lookup(5).report.copied===1");
  require(eval("dispatch(9,'dismiss')").toBool(), "dismiss cancelled only");
  require(!eval("dispatch(9,'pause')").toBool(), "removed ticket accepted");
  dismiss();
  // Same source folder as the paused primary. A directory gate may be held.
  eval("startFor(pane,primary.sourcesJson,'/work/shared')");
  check("lookup(10).opened");
  click("copyStart");
  check(
      "lookup(11) && lookup(11).reportJob.busy && lookup(11).report.phase===2");
  require(eval("dispatch(11,'cancel')").toBool(), "cancel same-directory peer");
  check("!lookup(11).reportJob.busy && lookup(11).report.phase===4");
  dismiss();
  click("operationIndicator");
  check("opened && selected===11");
  click("operationExpand");
  check("expansion.value===1 && primary.report.pauseStatus==='paused'");
  status("operationStatus1", "Paused");
  status("operationStatus2", "Name conflicts");
  click("operationDetails1");
  check("primary.opened");
  fprintf(stderr, "PASS operation center isolated tickets conflict failure "
                  "retry and pause\n");
}
