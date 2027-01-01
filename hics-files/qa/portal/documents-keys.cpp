#include "../choose-folder.hpp"
// REQ-KBD-131 / REQ-INT-192. The private portal peer verifies the received fd.
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSettings>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *w, QQuickItem *view, QObject *model, QObject *activation) {
    const auto root = qEnvironmentVariable("PORTAL_CASE");
    const auto source = qEnvironmentVariable("ORIGINAL_FILE");
    const auto granted = qEnvironmentVariable("GRANTED_FILE");
    const auto folder = qEnvironmentVariable("GRANTED_FOLDER");
    const auto target = root + "/private-copy";
    const auto mount = qEnvironmentVariable("XDG_RUNTIME_DIR") + "/doc/";
    QSettings info("/.flatpak-info", QSettings::IniFormat);
    if (info.value("Application/name").toString() != "org.hics.Files" ||
        !QFile::exists("/app/bin/hics-fm-app") || source.isEmpty() || QFile::exists(source) ||
        !mount.startsWith("/run/user/") || !granted.startsWith(mount) || !folder.startsWith(mount))
        qFatal("Expected an installed sandbox with only Documents grants");
    auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = item("commandQuery");
    QSignalSpy selected(activation, SIGNAL(externalSelected(QString,QString,bool)));
    if (!palette || !query || !selected.isValid()) qFatal("Missing command or chooser controls");
    auto fail = [&](const char *label) {
        auto *dialog = w->findChild<QObject *>("copyDialog");
        auto *job = w->findChild<QObject *>("copyJob");
        auto *path = item("copyDestinationPath");
        const auto report = job ? QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object()
                                : QJsonObject{};
        std::fprintf(stderr, "Documents keyboard failed at %s focus=%s pathMatches=%d conflicts=%d "
                             "phase=%d copied=%d failed=%d skipped=%d\n", label,
                     w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                     int(path && path->property("text").toString() == target),
                     dialog ? dialog->property("conflictsLeft").toInt() : -1,
                     report["phase"].toInt(-1), report["copied"].toInt(-1),
                     report["failed"].toInt(-1), report["skipped"].toInt(-1));
        std::fflush(stderr);
        w->grabWindow().save(root + "/stalled.png");
        std::exit(46);
    };
    auto wait = [&](auto condition, const char *label) {
        if (!QTest::qWaitFor(condition, 5000)) fail(label);
    };
    auto idle = [&] {
        return !model->property("busy").toBool() && !model->property("refreshing").toBool() &&
               !activation->property("preparing").toBool() && !activation->property("portalBusy").toBool();
    };
    auto type = [&](const QByteArray &text) {
        for (char c : text) QTest::keyClick(w, c);
    };
    auto command = [&](const char *code) {
        QTest::keyClick(w, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        wait([&] { return palette->property("opened").toBool() && query->hasActiveFocus(); }, "palette");
        type(QByteArray(code).toLower());
        wait([&] { return palette->property("selectedCode").toString() == code; }, code);
        if (QByteArray(code) == "copyTo" && !w->grabWindow().save(root + "/keyboard-command.png"))
            qFatal("Missing keyboard command frame");
        QTest::keyClick(w, Qt::Key_Return);
        wait([&] { return !palette->property("visible").toBool(); }, "command submitted");
    };
    wait([&] { return idle() && view->hasActiveFocus() && !model->property("location").toString().isEmpty(); },
         "initial file view");
    // Run the same cancellation, malformed responses and grants as mock.py.
    for (int n = 0; n < 13; ++n) {
        command(n == 12 ? "externalFolder" : "externalFile");
        wait([&] {
            return QFile::exists(root + "/done" + QString::number(n)) && idle() &&
                   (n != 11 || QFile::exists(root + "/fd")) &&
                   (n != 12 || model->property("count").toInt() == 1);
        }, "chooser response");
        const bool error = !activation->property("portalError").toString().isEmpty();
        if (error != (n > 0 && n < 11) || selected.size() != (n < 11 ? 0 : n - 10) ||
            (n < 12 && model->property("count").toInt() != 0))
            qFatal("Unexpected chooser result %d", n);
        if (n >= 11 && (selected.last().at(2).toBool() != (n == 12) ||
                        QUrl(selected.last().at(0).toString()).toLocalFile() != (n == 12 ? folder : granted)))
            qFatal("Unexpected grant %d", n);
    }
    wait([&] {
        const auto location = view->property("activeLocation").toString();
        return idle() && view->hasActiveFocus() && (location == folder || QUrl(location).toLocalFile() == folder);
    }, "granted folder");
    QFile direct(granted), nested(folder + "/a b.txt");
    if (direct.open(QIODevice::ReadWrite) || nested.open(QIODevice::ReadWrite) ||
        !nested.open(QIODevice::ReadOnly) || nested.readAll() != "portal proof")
        qFatal("Incorrect Documents access");
    nested.close();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    wait([&] { return view->property("selectionCount").toInt() == 1; }, "select document");
    QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
    auto *dialog = w->findChild<QObject *>("propertiesDialog");
    wait([&] {
        auto *name = item("propertiesDisplayName"), *size = item("propertiesSizeField");
        return dialog && dialog->property("opened").toBool() && name && name->isVisible() &&
               name->property("text").toString() == "a b.txt" && size && size->isVisible() &&
               size->property("value").toString().simplified().section(' ', 0, 0) == "12";
    }, "visible name and size");
    if (!w->grabWindow().save(root + "/properties.png")) qFatal("Missing properties frame");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !dialog->property("visible").toBool() && view->hasActiveFocus(); }, "close properties");
    if (!QDir().mkdir(target)) qFatal("Missing private destination");
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
    wait([&] {
        const auto reason = model->property("clipboardError").toString();
        return !model->property("clipboardBusy").toBool() && reason.contains("Копировать в") &&
               !reason.contains("clipboard.");
    }, "refuse clipboard path");
    command("copyTo");
    if (!chooseFolder(w, nullptr, target, "copyTo")) fail("Documents destination picker");
    auto *copyDialog = w->findChild<QObject *>("copyDialog");
    wait([&] {
        auto *path = item("copyDestinationPath");
        return copyDialog && copyDialog->property("opened").toBool() &&
               path && path->isVisible() && path->isEnabled() && item("copyStart");
    }, "open copy dialog");
    auto *path = item("copyDestinationPath"), *startButton = item("copyStart");
    auto tabTo = [&](QQuickItem *control, const char *label) {
        for (int i = 0; i < 48 && !control->hasActiveFocus(); ++i)
            QTest::keyClick(w, Qt::Key_Tab);
        if (!control->hasActiveFocus() || !control->isEnabled()) fail(label);
    };
    QFile copy(target + "/a b.txt");
    auto ready = [&] {
        const auto conflicts = copyDialog->property("conflictsLeft");
        return path->property("text").toString() == target && startButton->isEnabled() &&
               conflicts.isValid() && conflicts.toInt() == 0;
    };
    wait(ready, "selected private path and completed conflict scan");
    tabTo(startButton, "copy button focus");
    if (!ready() || copy.exists()) fail("keyboard consent");
    std::fprintf(stderr, "Documents copy confirmed pathMatches=1 conflicts=0 focus=copyStart\n");
    QTest::keyClick(w, Qt::Key_Space);
    auto *job = w->findChild<QObject *>("copyJob");
    auto *names = w->findChild<QObject *>("copyNameCheck");
    auto *consent = item("confirmCopyNames");
    wait([&] {
        return (job && !job->property("snapshot").toString().isEmpty()) ||
               (names && names->property("opened").toBool() && consent && consent->isEnabled());
    }, "copy preflight");
    if (names && names->property("opened").toBool()) {
        auto *summary = names->findChild<QQuickItem *>("nameReviewSummary");
        const auto warning = QCoreApplication::translate(
            "NameReview", "Could not check names. The receiving system may reject them.");
        if (!summary || !summary->isVisible() || summary->property("text").toString() != warning ||
            !ready() || copy.exists()) fail("unexpected name review");
        tabTo(consent, "name review confirmation focus");
        QTest::keyClick(w, Qt::Key_Space);
        std::fprintf(stderr, "Documents keyboard accepted unavailable name preflight\n");
    }
    wait([&] {
        if (!job || job->property("busy").toBool() || !job->property("canUndo").toBool()) return false;
        const auto report = QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object();
        return report["copied"].toInt(-1) == 1 && report["failed"].toInt(-1) == 0 &&
               report["skipped"].toInt(-1) == 0 && copy.exists();
    }, "single successful copy");
    if (!copy.open(QIODevice::ReadOnly) || copy.readAll() != "portal proof" ||
        !w->grabWindow().save(root + "/copy.png")) fail("wrong private copy");
    copy.close();
    QFile request(root + "/revoke");
    if (!request.open(QIODevice::WriteOnly)) fail("request revocation");
    request.close();
    wait([&] { return QFile::exists(root + "/revoked"); }, "Documents revocation");
    if (direct.open(QIODevice::ReadOnly) || nested.open(QIODevice::ReadOnly) || QFile::exists(source))
        fail("grant survived revocation");
    qApp->quit();
}

static void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *model = w->findChild<QObject *>("folderModel");
            auto *activation = w->findChild<QObject *>("fileActivation");
            if (!view || !model || !activation) continue;
            timer->stop();
            exercise(w, view, model, activation);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(start)
