#include <QTemporaryFile>
#include <QAccessible>
#ifdef Q_OS_LINUX
#include <fcntl.h>
#include <unistd.h>
#endif
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QLocale::setDefault(QLocale::c());
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 440; height: 128; color: "#20242b"
            property real bytes: 0
            property real size: 0
            property int stage: MotionProgress.Working
            MotionProgress {
                objectName: "progress"
                x: 20; y: 20; width: 400
                total: win.size; confirmed: win.bytes; phase: win.stage
                description: ["Copying", "Synchronizing", "Complete", "Sync failed", "Cancelled"][phase]
                textColor: "#ffffff"; trackColor: "#595e69"; fillColor: "#84d9ff"
            }
            function finalizing(): void { stage = MotionProgress.Finalizing }
            function failure(): void { stage = MotionProgress.Failed }
            function cancelled(): void { stage = MotionProgress.Cancelled }
            function retry(): void { stage = MotionProgress.Working }
            function commit(): void { stage = MotionProgress.Succeeded }
        }
    )",QUrl("qrc:/progress.qml"));
    QAccessible::setActive(true);
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *item=win->findChild<QQuickItem *>("progress");
    if (!item) return 2;
    auto transition=[&](const char *name) {return QMetaObject::invokeMethod(win,name);};
    auto check=[&](int percent,QString label) {
        const auto frame=win->grabWindow();
        auto *a=QAccessible::queryAccessibleInterface(item);
        if (!a || frame.isNull()) return false;
        int filled=0;
        for (int y=0;y<frame.height();++y) {
            int pixels=0;
            for (int x=0;x<frame.width();++x)
                if (frame.pixelColor(x,y)==QColor("#84d9ff")) ++pixels;
            filled=std::max(filled,pixels);
        }
        qInfo()<<a->text(QAccessible::Name)<<filled;
        return a->text(QAccessible::Name)==label && item->property("percent").toInt()==percent
            && item->property("successful").toBool()==(percent==100)
            && std::abs(filled-std::max(percent,0)*4*win->devicePixelRatio())<=3;
    };
    if (!check(-1,"Copying")) return 3;
    auto unknown=win->grabWindow();
    win->setProperty("bytes",256);
    if (!check(-1,"Copying") || unknown!=win->grabWindow()) return 4;
    win->setProperty("size",1024);
    if (!check(25,"Copying · 25%")) return 5;
    win->setProperty("size",100);
    win->setProperty("bytes",29);
    if (!check(29,"Copying · 29%")) return 16;
    win->setProperty("size",1024);
    QTemporaryFile output;
    if (!output.open() || output.write(QByteArray(1024,'x'))!=1024 || !output.flush()) return 6;
    win->setProperty("bytes",output.size());
    if (!check(99,"Copying · 99%") || !transition("finalizing") || !check(99,"Synchronizing · 99%")) return 7;
    if (argc>2 && !win->grabWindow().save(QString::fromLocal8Bit(argv[2]))) return 8;
#ifdef Q_OS_LINUX
    // Same inode, deliberately non-syncable descriptor. No storage fault needed.
    const int fd=::open(QFile::encodeName(output.fileName()).constData(),O_PATH|O_CLOEXEC);
    if (fd<0) return 9;
    const bool refused=::fsync(fd)==-1 && errno==EBADF;
    ::close(fd);
    if (!refused) return 10;
#endif
    if (!transition("failure") || !check(-1,"Sync failed")
        || !transition("retry") || !check(99,"Copying · 99%")
        || !transition("cancelled") || !check(-1,"Cancelled")) return 11;
    if (!transition("retry") || !transition("finalizing")) return 12;
#ifdef Q_OS_LINUX
    if (::fsync(output.handle())) return 13;
#endif
    if (!transition("commit") || !check(100,"Complete · 100%")) return 14;
    return warned ? 15 : 0;
}
