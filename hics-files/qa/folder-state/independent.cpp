#include <QDir>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQuickWindow>
#include <QTimer>
#include <QTest>
#include <QUrl>

static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static QString first, second;
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto *m = w->findChild<QObject *>("folderModel");
            auto *v = w->findChild<QObject *>("folderView");
            if (!m || !v || m->property("busy").toBool() || m->property("refreshing").toBool() ||
                m->property("sorting").toBool() || !m->property("totalCount").toInt()) continue;
            auto path = m->property("location").toString();
            auto home = QDir::homePath();
            auto a = home + "/A";
            auto b = home + "/B";
            auto check = [](bool ok) {
                if (!ok) {
                    fprintf(stderr,"tab invariant failed at step %d\n",step);
                    std::_Exit(20+step);
                }
            };
            auto navigate = [&](QString to) {
                check(QMetaObject::invokeMethod(m,"openDirectory",Q_ARG(QString,to)));
            };
            auto choose = [&](int row) {
                check(QMetaObject::invokeMethod(m,"selectRow",Q_ARG(int,row),Q_ARG(int,0)));
            };
            auto selected = [&]() {
                QString json;
                check(QMetaObject::invokeMethod(m,"selectedUrisJson",Q_RETURN_ARG(QString,json)));
                return QJsonDocument::fromJson(json.toUtf8()).array();
            };
            auto activate = [&](int index) {
                check(QMetaObject::invokeMethod(w,"switchTab",Q_ARG(QVariant,index)));
            };
            auto isFirst = [&]() {
                check(path==a && selected()==QJsonArray{first});
                check(v->property("mode")=="icons" && v->property("zoomLevel").toInt()==2);
                check(m->property("canBack").toBool() && m->property("canForward").toBool());
            };
            switch (step) {
            case 0: navigate(a); break;
            case 1: check(path==a); navigate(b); break;
            case 2: check(path==b); check(QMetaObject::invokeMethod(m,"goBack")); break;
            case 3:
                check(path==a);
                QTest::keyClick(w,Qt::Key_1,Qt::ControlModifier);
                v->setProperty("zoomLevel",2);
                break;
            case 4:
                choose(0);
                first=selected().at(0).toString();
                check(!first.isEmpty());
                isFirst();
                check(QMetaObject::invokeMethod(w,"openNewTab",Q_ARG(QVariant,a)));
                break;
            case 5:
                check(path==a && selected().isEmpty() && !m->property("canBack").toBool() &&
                      !m->property("canForward").toBool());
                QTest::keyClick(w,Qt::Key_2,Qt::ControlModifier);
                v->setProperty("zoomLevel",1);
                choose(1);
                second=selected().at(0).toString();
                check(!second.isEmpty() && first!=second);
                break;
            case 6: activate(0); break;
            case 7:
                isFirst();
                check(QMetaObject::invokeMethod(w,"arrangeTabs",Q_ARG(QVariant,"duplicate"),Q_ARG(QVariant,0),Q_ARG(QVariant,-1)));
                break;
            case 8:
                isFirst();
                choose(1);
                check(selected()==QJsonArray{second});
                check(QMetaObject::invokeMethod(w,"closeTab"));
                break;
            case 9:
                check(path==a && v->property("mode")=="list" && v->property("zoomLevel").toInt()==1 &&
                      selected()==QJsonArray{second} && !m->property("canForward").toBool());
                activate(0); break;
            case 10:
                isFirst();
                check(QMetaObject::invokeMethod(m,"goForward"));
                break;
            case 11:
                check(path==b);
                puts("PASS independent tab selection navigation duplicate and layout");
                qApp->quit(); break;
            }
            ++step;
            return;
        }
    });
    timer->start(200);
}
Q_COREAPP_STARTUP_FUNCTION(run)
