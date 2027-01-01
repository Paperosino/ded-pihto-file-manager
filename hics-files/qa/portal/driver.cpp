#include "../choose-folder.hpp"
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTimer>
#include <QTest>
#include <QSignalSpy>
#include <QDir>
#include <QSettings>

static void drive() {
    if (qEnvironmentVariable("PORTAL_MODE") == "frontend")
        QTimer::singleShot(16000, qApp, [] { QCoreApplication::exit(45); });
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        for (auto window: QGuiApplication::allWindows()) {
            auto w = qobject_cast<QQuickWindow*>(window);
            if (!w || !w->isVisible()) continue;
            auto model = w->findChild<QObject*>("folderModel");
            auto activation = w->findChild<QObject*>("fileActivation");
            auto registry = w->findChild<QObject*>("actionRegistry");
            auto view = w->findChild<QQuickItem*>("folderView");
            if (!model || !view || !activation || !registry || model->property("busy").toBool()
                || activation->property("portalBusy").toBool() || activation->property("preparing").toBool()) continue;
            auto click = [w](const char *name) {
                std::function<QQuickItem*(QQuickItem*)> find = [&](QQuickItem *parent)->QQuickItem* {
                    if (!parent->isVisible()) return nullptr;
                    if (parent->objectName() == name) return parent;
                    for(auto *child:parent->childItems()) if(auto match=find(child))return match;
                    return nullptr;
                };
                auto button = find(w->contentItem());
                if (!button || !button->isVisible() || !button->isEnabled()) return false;
                const auto point = button->mapToScene(button->boundingRect().center()).toPoint();
                QTest::mouseMove(w,point);
                QTest::mouseClick(w,Qt::LeftButton,Qt::NoModifier,point);
                return true;
            };
            auto dispatch = [registry](const char* code) {
                QVariant ok;
                if (!QMetaObject::invokeMethod(registry,"dispatch",Q_RETURN_ARG(QVariant,ok),
                    Q_ARG(QVariant,QVariant(code))) || !ok.toBool()) QCoreApplication::exit(11);
            };
            auto root = qEnvironmentVariable("PORTAL_CASE");
            if (qEnvironmentVariable("PORTAL_MODE") == "documents" &&
                QFile::exists(root+"/selected/a b.txt")) { QCoreApplication::exit(24); return; }
            const auto original = qEnvironmentVariable("ORIGINAL_FILE");
            const auto target = root + "/private-copy";
            if (step >= 18) {
                static int polls = 0;
                if (++polls == 40) {
                    fprintf(stderr,"private copy stalled at %d, location %s\n", step,qPrintable(view->property("activeLocation").toString()));
                    w->grabWindow().save(root+"/stalled.png");
                    QCoreApplication::exit(33); return;
                }
            }
            if (!original.isEmpty() && step == 0) {
                QSettings info("/.flatpak-info", QSettings::IniFormat);
                if (info.value("Application/name").toString() != "org.hics.Files" ||
                    QFile::exists(original) || !QFile::exists("/app/bin/hics-fm-app")) {
                    QCoreApplication::exit(29); return;
                }
            }
            auto error = activation->property("portalError").toString();
            if (qEnvironmentVariable("PORTAL_MODE") == "frontend") {
                static QSignalSpy selected(activation, SIGNAL(externalSelected(QString,QString,bool)));
                if (!selected.isValid()) { QCoreApplication::exit(41); return; }
                if (model->property("location").toString().isEmpty()) return;
                if (step == 0 || step == 3) {
                    if (click("openMenuButton")) ++step;
                    return;
                }
                if (step == 1 || step == 4) {
                    if (click(step == 1 ? "externalFileAction" : "externalFolderAction")) ++step;
                    return;
                }
                if (selected.isEmpty()) return;
                if (selected.size() != 1 || !error.isEmpty()) { QCoreApplication::exit(43); return; }
                const auto args = selected.first();
                const bool folder = step == 5;
                const auto uri = QUrl(args.at(0).toString());
                const auto path = uri.toLocalFile();
                QFile payload(folder ? path + "/a b.txt" : path);
                if (args.at(2).toBool() != folder || !uri.isLocalFile() ||
                    !path.startsWith(qEnvironmentVariable("XDG_RUNTIME_DIR") + "/doc/") ||
                    !payload.open(QIODevice::ReadOnly) || payload.readAll() != "portal proof" ||
                    QFile::exists(original)) { QCoreApplication::exit(42); return; }
                const auto location = view->property("activeLocation").toString();
                if (folder && (model->property("count").toInt() != 1 ||
                    (location != path && QUrl(location).toLocalFile() != path))) {
                    return;
                }
                selected.takeFirst();
                if (!w->grabWindow().save(root + (folder ? "/directory.png" : "/file.png"))) {
                    QCoreApplication::exit(44); return;
                }
                if (folder) QCoreApplication::exit(0);
                else ++step;
                return;
            }
            if (step == 16) {
                auto dialog = w->findChild<QObject*>("propertiesDialog");
                auto name = w->findChild<QQuickItem*>("propertiesDisplayName");
                auto size = w->findChild<QQuickItem*>("propertiesSizeField");
                if (!dialog || !dialog->property("visible").toBool() ||
                    !name || !name->isVisible() || !size || !size->isVisible()) return;
                if (name->property("text").toString() != "a b.txt" ||
                    size->property("value").toString().simplified().section(' ',0,0) != "12") return;
                if (!w->grabWindow().save(root+"/properties.png")) { QCoreApplication::exit(27); return; }
                QTest::keyClick(w,Qt::Key_Escape);
                step = 17;
                return;
            }
            if (step == 17) {
                auto dialog = w->findChild<QObject*>("propertiesDialog");
                if (dialog && dialog->property("visible").toBool()) return;
                if (!original.isEmpty()) {
                    QFile writable(qEnvironmentVariable("GRANTED_FOLDER")+"/a b.txt");
                    QFile direct(qEnvironmentVariable("GRANTED_FILE"));
                    if (writable.open(QIODevice::ReadWrite) || direct.open(QIODevice::ReadWrite) ||
                        !QDir().mkdir(target)) { QCoreApplication::exit(30); return; }
                    view->forceActiveFocus();
                    QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
                    QTest::keyClick(w,Qt::Key_C,Qt::ControlModifier);
                    step = 22;
                    return;
                }
                step = 21;
                return;
            }
            if (step == 22) {
                if (model->property("clipboardBusy").toBool()) return;
                const auto reason = model->property("clipboardError").toString();
                if (!reason.contains("Копировать в") || reason.contains("clipboard.")) {
                    QCoreApplication::exit(34); return;
                }
                dispatch("copyTo");
                step = 18;
                return;
            }
            if (step == 18) {
                auto path = w->findChild<QQuickItem*>("copyDestinationPath");
                if (!path || !path->isVisible() || !path->isEnabled()) return;
                step = -1;
                if (!chooseFolder(w, path, target)) { QCoreApplication::exit(31); return; }
                step = 19;
                return;
            }
            if (step == 19) {
                if (!click("copyStart")) return;
                step = 20;
                return;
            }
            if (step == 20) {
                QFile copy(target+"/a b.txt");
                auto job = w->findChild<QObject*>("copyJob");
                if (!job || job->property("busy").toBool() || !copy.exists()) return;
                if (!job->property("canUndo").toBool() || !copy.open(QIODevice::ReadOnly) ||
                    copy.readAll() != "portal proof" || !w->grabWindow().save(root+"/copy.png")) {
                    QCoreApplication::exit(32); return;
                }
                step = 21;
                return;
            }
            if (step == 21) {
                QFile request(root+"/revoke");
                if (!request.open(QIODevice::WriteOnly)) { QCoreApplication::exit(28); return; }
                step = 15;
                return;
            }
            if (step == 15) {
                if (!QFile::exists(root+"/revoked")) return;
                QFile selected(qEnvironmentVariable("GRANTED_FILE"));
                QFile nested(qEnvironmentVariable("GRANTED_FOLDER")+"/a b.txt");
                QCoreApplication::exit(selected.open(QIODevice::ReadOnly) ||
                                       nested.open(QIODevice::ReadOnly) ? 26 : 0);
                return;
            }
            if (step > 1 && !QFile::exists(root+"/done"+QString::number(step-2))) return;
            fprintf(stderr,"portal step %d count %d error %d\n",step,model->property("count").toInt(),!error.isEmpty());
            if (step < 14 && model->property("count").toInt() != 0) { QCoreApplication::exit(12); return; }
            switch(step) {
            case 0: if(!QFile::exists(root+"/ready")) {QFile marker(root+"/ready"); if(!marker.open(QIODevice::WriteOnly)) QCoreApplication::exit(18);return;} if(!click("openMenuButton")) return; break;
            case 1:
                if (!w->grabWindow().save(root+"/menu.png")) { QCoreApplication::exit(19); return; }
                if (!click("externalFileAction")) return;
                break;
            case 2:
                if (!error.isEmpty()) { QCoreApplication::exit(13); return; }
                dispatch("externalFile"); break;
            case 3: case 4: case 5: case 6: case 7: case 8: case 9: case 10: case 11: case 12:
                if (error.isEmpty()) { QCoreApplication::exit(14); return; }
                dispatch("externalFile"); break;
            case 13:
                if (!error.isEmpty() || !QFile::exists(root+"/fd")) { QCoreApplication::exit(15); return; }
                dispatch("externalFolder"); break;
            case 14:
                if (!error.isEmpty() || model->property("count").toInt()!=1 ||
                    !view->property("activeLocation").toString().endsWith("/selected")) {
                    QCoreApplication::exit(16); return;
                }
                if (qEnvironmentVariable("PORTAL_MODE") == "documents") {
                    QFile nested(qEnvironmentVariable("GRANTED_FOLDER")+"/a b.txt");
                    if (!nested.open(QIODevice::ReadOnly) || nested.readAll()!="portal proof") {
                        QCoreApplication::exit(25); return;
                    }
                    view->forceActiveFocus();
                    QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
                    QTest::keyClick(w,Qt::Key_Return,Qt::AltModifier);
                    step = 16;
                    return;
                }
                QCoreApplication::exit(); return;
            }
            ++step;
            return;
        }
    });
    timer->start(320);
}
Q_COREAPP_STARTUP_FUNCTION(drive)
