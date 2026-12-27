#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTimer>
#include <QTest>
#include <QFile>
#include <cstdlib>

static QQuickItem *visibleItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name && root->isEnabled()) return root;
    for (auto *child : root->childItems())
        if (auto *match = visibleItem(child, name)) return match;
    return nullptr;
}

static void run() {
    auto *timer = new QTimer(qApp);
    timer->setInterval(160);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static int step = 0, ticks = 0;
        const auto mode = qgetenv("FILES_ACTION_CASE");
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *model = w->findChild<QObject *>("folderModel");
            if (!model || model->property("busy").toBool() ||
                model->property("totalCount").toInt() < 1) continue;
            auto item = [w](const char *name) {
                return visibleItem(w->contentItem(), name);
            };
            auto click = [&](const char *name, bool background = false) {
                auto *i = item(name);
                if (!i) return false;
                const auto point = i->mapToScene({i->width() * .5, i->height() * (background ? .75 : .5)}).toPoint();
                if (!QRect({}, w->size()).contains(point)) return false;
                QTest::mouseMove(w, point);
                QTest::mouseClick(w, background ? Qt::RightButton : Qt::LeftButton, Qt::NoModifier, point);
                return true;
            };
            auto finish = [&] {
                timer->stop();
                w->grabWindow().save(QString::fromUtf8(qgetenv("FILES_ACTION_FRAME")));
                QCoreApplication::quit();
            };
            if (++ticks > 120) {
                fprintf(stderr, "timeout %s step=%d\n", mode.constData(), step);
                finish();
                std::exit(11);
            }
            if (mode.startsWith("template")) {
                if (step == 0 && click("folderView", true)) ++step;
                else if (step == 1 && click("createTemplateAction")) ++step;
                else if (step == 2 && item("templateChoice0")) {
                    w->grabWindow().save(QString::fromUtf8(qgetenv("FILES_PICKER_FRAME")));
                    if (mode == "template") {
                        if (click("templateChoice0")) ++step;
                    } else {
                        QTest::keyClick(w, Qt::Key_Return);
                        ++step;
                    }
                } else if (step == 3) {
                    auto *field = item("newFolderName");
                    if (!field || !field->hasActiveFocus()) return;
                    if (field->property("text").toString() != "Note.md") std::exit(12);
                    if (mode == "template-swap") {
                        if (!QFile::rename("Templates/Note.md", "old.md") ||
                            !QFile::copy("other", "Templates/Note.md")) std::exit(14);
                    }
                    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
                    for (auto key : {Qt::Key_N, Qt::Key_E, Qt::Key_W, Qt::Key_Period, Qt::Key_M, Qt::Key_D})
                        QTest::keyClick(w, key);
                    QTest::keyClick(w, Qt::Key_Return);
                    ++step;
                } else if (step == 4 && !model->property("creatingDirectory").toBool()) {
                    if (mode == "template") {
                        if (QFile::exists("new.md") && !item("newFolderName")) finish();
                    } else if (item("newFolderName") && !model->property("creationError").toString().isEmpty()) {
                        const auto error = model->property("creationError").toString();
                        if (error.contains("file:///") || error.contains("vfs.source_changed")) std::exit(15);
                        finish();
                    }
                }
            } else {
                if (step == 0 && click("viewButton")) ++step;
                else if (step == 1 && click("viewOptionsAction")) ++step;
                else if (step == 2) {
                    auto *action = item("autoMountRemovableAction");
                    if (!action || !action->hasActiveFocus()) {
                        QTest::keyClick(w, Qt::Key_Down);
                        return;
                    }
                    if (action->property("checked").toBool() != (mode == "disable")) std::exit(13);
                    if (mode == "verify") { finish(); return; }
                    w->grabWindow().save(QString::fromUtf8(qgetenv("FILES_PICKER_FRAME")));
                    QTest::keyClick(w, Qt::Key_Space);
                    ++step;
                } else if (step == 3) {
                    QFile config(QString::fromUtf8(qgetenv("XDG_CONFIG_HOME")) + "/hics-fm/config.toml");
                    if (config.open(QIODevice::ReadOnly) && config.readAll().contains(
                            mode == "enable" ? "auto_mount_removable = true" : "auto_mount_removable = false")) finish();
                }
            }
            return;
        }
    });
    timer->start();
}
Q_COREAPP_STARTUP_FUNCTION(run)
