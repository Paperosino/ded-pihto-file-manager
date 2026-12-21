#include <QDir>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <unistd.h>

static QQuickItem *visibleItem(QQuickItem *root, const char *name) {
    if (!root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = visibleItem(child,name)) return found;
    return nullptr;
}

static void run() {
    auto *timer = new QTimer(qApp);
    QTimer::singleShot(30000, qApp, [] { std::_Exit(99); });
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        const auto dir = qEnvironmentVariable("FIXTURE");
        const auto home = QDir::homePath();
        const auto args = QCoreApplication::arguments();
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto find = [w](const char *name) { return w->findChild<QObject *>(name); };
            auto *m = find("folderModel");
            auto *v = w->findChild<QQuickItem *>("folderView");
            auto *reg = find("actionRegistry");
            if (!m || !v || !reg || m->property("busy").toBool() ||
                m->property("refreshing").toBool() || !m->property("totalCount").toInt()) continue;
            auto path = m->property("location").toString();
            auto check = [&](bool ok) {
                if (!ok) {
                    fprintf(stderr,"layout invariant step %d location %s\n",step,qPrintable(path));
                    std::_Exit(30+step);
                }
            };
            auto dispatch = [&](QString code) {
                QVariant result;
                check(QMetaObject::invokeMethod(reg,"dispatch",Q_RETURN_ARG(QVariant,result),
                                               Q_ARG(QVariant,QVariant(code))) && result.toBool());
            };
            auto click = [&](const char *name) {
                auto *b = visibleItem(w->contentItem(),name);
                if (!b || !b->isEnabled() || !b->isVisible() || b->width() < 1) return false;
                auto point = b->mapToScene(b->boundingRect().center()).toPoint();
                QTest::mouseMove(w,point);
                QTest::mouseClick(w,Qt::LeftButton,Qt::NoModifier,point);
                return true;
            };
            auto frame = [&](QString name) { check(w->grabWindow().save(dir+"/"+name+".png")); };
            if (args.contains("--spatial")) {
                if (path == home) return;
                check(args.contains("--new-window") && w->property("spatialMode").toBool());
                const auto leaf = QDir(path).dirName();
                check(path == home+"/"+leaf && QStringList{"A","B","C"}.contains(leaf));
                if (!step) {
                    QFile proof(dir+"/"+leaf);
                    check(proof.open(QIODevice::NewOnly | QIODevice::WriteOnly));
                    proof.write(QByteArray::number(getpid()));
                    ++step;
                }
                if (QFile::exists(dir+"/release")) qApp->quit();
                return;
            }
            if (qEnvironmentVariableIsSet("SPATIAL_TEST")) {
                check(path == home);
                if (step == 0) dispatch("spatialMode");
                else if (step <= 3) {
                    check(w->property("spatialMode").toBool());
                    check(QMetaObject::invokeMethod(w,"activateRow",Q_ARG(QVariant,QVariant(step-1)),
                                                    Q_ARG(QVariant,QVariant(false))));
                } else {
                    for (auto name : {"A","B","C"}) if (!QFile::exists(dir+"/"+name)) return;
                    dispatch("spatialMode");
                    check(!w->property("spatialMode").toBool());
                    QFile release(dir+"/release");
                    check(release.open(QIODevice::NewOnly | QIODevice::WriteOnly));
                    fprintf(stderr,"PASS spatial three sibling windows and unchanged parent\n");
                    qApp->quit();
                }
            } else {
                auto *s = find("folderModelSecondary");
                auto *editor = find("keyEditor");
                switch(step) {
                case 0: dispatch("keyboardEdit"); break;
                case 1:
                    if (!editor || !editor->property("opened").toBool()) return;
                    frame("editor");
                    if (!click("scheme-orthodox")) return;
                    break;
                case 2:
                    if (!w->property("orthodoxLayout").toBool()) {
                        fprintf(stderr,"scheme error %s\n",qPrintable(editor->property("message").toString()));
                        return;
                    }
                    QTest::keyClick(w,Qt::Key_Escape);
                    break;
                case 3:
                    if (!s || s->property("busy").toBool() || !w->property("splitOpen").toBool()) return;
                    check(QMetaObject::invokeMethod(m,"openDirectory",Q_ARG(QString,home+"/A")));
                    check(QMetaObject::invokeMethod(s,"openDirectory",Q_ARG(QString,home+"/B")));
                    break;
                case 4:
                    if (s->property("busy").toBool() || path != home+"/A" ||
                        s->property("location").toString()!=home+"/B") return;
                    v->forceActiveFocus();
                    check(QMetaObject::invokeMethod(m,"selectRow",Q_ARG(int,0),Q_ARG(int,0)));
                    break;
                case 5:
                    frame("panes");
                    QTest::keyClick(w,Qt::Key_F5);
                    break;
                case 6:
                    if (!find("copyDialog")->property("opened").toBool()) return;
                    frame("copy");
                    if (!click("copyStart")) return;
                    break;
                case 7:
                    if (!QFile::exists(home+"/B/first") || find("copyJob")->property("busy").toBool()) return;
                    if (qEnvironmentVariableIsSet("NOTIFY_ACTION")) break;
                    fprintf(stderr,"PASS Orthodox F5 copied to opposite pane\n");
                    qApp->quit();
                    break;
                case 8:
                    if (qEnvironmentVariable("NOTIFY_ACTION") == "open") {
                        if (path != home+"/B") return;
                        frame("opened");
                        qApp->quit();
                    } else {
                        auto *button = visibleItem(w->contentItem(),"undoCopyButton");
                        if (!button || !button->property("text").toString().contains("Подтверд",Qt::CaseInsensitive)) return;
                        frame("confirm");
                        check(click("undoCopyButton"));
                    }
                    break;
                case 9:
                    if (QFile::exists(home+"/B/first") || find("copyJob")->property("busy").toBool()) return;
                    check(QFile::exists(home+"/A/first"));
                    qApp->quit();
                    break;
                }
            }
            fprintf(stderr,"stage %d\n",step++);
            return;
        }
    });
    timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(run)
