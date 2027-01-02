#include "palette.h"
#include "palette_roles.h"
#include <QCoreApplication>
#include <QTemporaryDir>
#include <QSaveFile>
#include <QJsonObject>
#include <QJsonDocument>
#include <QTimer>
#include <QDir>
#include <QFile>
#include <QElapsedTimer>
#include <sys/stat.h>
#include <cstdio>

int main(int argc, char** argv) {
    QCoreApplication app(argc, argv);
    QTemporaryDir temporary;
    if (!temporary.isValid()) return 10;
    qputenv("XDG_STATE_HOME", temporary.path().toUtf8());
    const bool missingAtStart = argc > 1 && QByteArray(argv[1]) == "--missing";
    if (!missingAtStart) QDir().mkpath(temporary.path() + "/hics");
    const auto path = temporary.path() + "/hics/scheme.json";
    auto write = [&](const QByteArray& bytes) {
        QSaveFile file(path);
        return file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size() && file.commit();
    };
    auto scheme = [](const QString& colour) {
        QJsonObject colours;
        const auto defaults = hicsFallbackColours();
        for (auto it = defaults.cbegin(); it != defaults.cend(); ++it)
            colours.insert(it.key(), colour);
        return QJsonDocument(QJsonObject{{"colours", colours}}).toJson();
    };
    if (!missingAtStart && !write(scheme("123456"))) return 11;
    QElapsedTimer lastWrite;
    // A conflicting preview in config must not replace the state snapshot.
    const auto config = temporary.path() + "/config";
    qputenv("XDG_CONFIG_HOME", config.toUtf8());
    if (!QDir().mkpath(config + "/hics")) return 38;
    QFile preview(config + "/hics/scheme.json");
    const auto previewBytes = scheme("00bbcc");
    if (!preview.open(QIODevice::WriteOnly) || preview.write(previewBytes) != previewBytes.size()) return 39;
    preview.close();
    // A cached scheme and a stale session fallback must not opt KDE into HICS.
    qputenv("XDG_SESSION_DESKTOP", "hics");
    qputenv("XDG_CURRENT_DESKTOP", "KDE:NotHICS");
    {
        HicsPalette other;
        if (other.shellSession()) return 81;
    }
    qunsetenv("XDG_CURRENT_DESKTOP");
    {
        HicsPalette fallback;
        if (!fallback.shellSession()) return 82;
    }
    qputenv("XDG_CURRENT_DESKTOP", "HICS:Hyprland");
    qunsetenv("XDG_SESSION_DESKTOP");
    HicsPalette palette;
    if (!palette.shellSession()) return 83;
    int stage = missingAtStart ? -1 : 0;
    QObject::connect(&palette, &HicsPalette::coloursChanged, &app, [&] {
        const auto value = palette.colours().value("surface").toString();
        const bool fallback = stage == -1 || stage == 6 || stage == 9 || stage == 12 || stage == 14 || stage == 16;
        if (palette.colours().size() != 74 || (fallback ? palette.colours() != hicsFallbackColours()
            : palette.colours().value("term15") != value || palette.colours().value("onPrimaryFixedVariant") != value)) { app.exit(19); return; }
        if (stage == -1 && palette.colours() == hicsFallbackColours()) {
            stage = 0;
            if (!QDir().mkpath(temporary.path() + "/hics") || !write(scheme("123456"))) app.exit(28);
        } else if (stage == 0 && value == "#123456") {
            stage = 1;
            if (!write(scheme("abcdef"))) app.exit(12);
        } else if (stage == 1 && value == "#abcdef") {
            stage = 2;
            if (!write("{broken")) app.exit(13);
            // This delay observes absence of an invalid update; it is not lifetime synchronization.
            QTimer::singleShot(200, &app, [&] {
                if (stage != 2 || palette.colours().value("surface") != "#abcdef") { app.exit(14); return; }
                stage = 3;
                if (!write(scheme("654321"))) app.exit(15);
            });
        } else if (stage == 3 && value == "#654321") {
            stage = 4;
            auto document = QJsonDocument::fromJson(scheme("fedcba")).object();
            auto colours = document.value("colours").toObject();
            colours.insert("outline", "#invalid");
            colours.insert("futureRole", "not-a-colour");
            document.insert("colours", colours);
            document.insert("paletteVersion", 999);
            if (!write(QJsonDocument(document).toJson())) app.exit(20);
        } else if (stage == 4 && value == "#fedcba") {
            if (palette.colours().value("outline") != hicsFallbackColours().value("outline")) { app.exit(21); return; }
            stage = 5;
            if (!write("{\"colours\":{\"surface\":\"ffffff\"}}")) app.exit(22);
            QTimer::singleShot(350, &app, [&] {
                if (stage != 5 || palette.colours().value("surface") != "#fedcba") { app.exit(23); return; }
                stage = 6;
                if (!QFile::remove(path)) app.exit(24);
            });
        } else if (stage == 6 && palette.colours() == hicsFallbackColours()) {
            stage = 7;
            if (!write(scheme("112233"))) app.exit(25);
        } else if (stage == 7 && value == "#112233") {
            stage = 9;
            if (!QDir(temporary.path() + "/hics").removeRecursively()) app.exit(26);
        } else if (stage == 9 && palette.colours() == hicsFallbackColours()) {
            stage = 10;
            if (!QDir().mkpath(temporary.path() + "/hics") || !write(scheme("445566"))) app.exit(27);
        } else if (stage == 10 && value == "#445566") {
            stage = 11;
            if (!write(scheme("999999"))) { app.exit(29); return; }
            QTimer::singleShot(65, &app, [&] {
                lastWrite.start();
                if (!write(scheme("a1B2c3"))) app.exit(30);
            });
        } else if (stage == 11 && value == "#a1B2c3") {
            if (!lastWrite.isValid() || lastWrite.elapsed() < 148) { app.exit(31); return; }
            std::printf("Trailing update after %lld ms\n",lastWrite.elapsed());
            stage = 12;
            if (!write(R"({"background":"000000","foreground":"ffffff","accent":"abcdef"})")) app.exit(32);
        } else if (stage == 12 && fallback) {
            stage = 13;
            QFile current(path);
            const auto data = scheme("223344");
            if (!current.open(QIODevice::WriteOnly|QIODevice::Truncate) || current.write(data)!=data.size()) app.exit(33);
            current.close();
        } else if (stage == 13 && value == "#223344") {
            stage = 14;
            if (!write(R"({"colours":{"background":"000000","foreground":"ffffff","accent":"123456"}})")) app.exit(34);
        } else if (stage == 14 && fallback) {
            stage = 15;
            if (!write(scheme("567890"))) app.exit(35);
        } else if (stage == 15 && value == "#567890") {
            stage = 16;
            if (!QFile::remove(path) || ::mkfifo(QFile::encodeName(path).constData(),0600)!=0) app.exit(36);
        } else if (stage == 16 && fallback) {
            stage = 17;
            if (!QFile::remove(path) || !write(scheme("654abc"))) app.exit(37);
        } else if (stage == 17 && value == "#654abc") {
            stage = 18;
            app.exit(0);
        } else app.exit(16);
    });
    QTimer::singleShot(9000, &app, [&] { std::fprintf(stderr,"palette deadline stage %d\n",stage); app.exit(17); });
    const int result = app.exec();
    if (result == 0 && stage == 18) std::puts("PASS: initial palette, atomic replacement, 74 roles, malformed retention, recovery, invalid-role fallback, partial retention, unknown fields, deletion fallback, file/directory recreation, debounce, compact palettes, in-place close, FIFO refusal");
    return result == 0 && stage != 18 ? 18 : result;
}
