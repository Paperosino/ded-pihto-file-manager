#include <QDir>
#include "manual.h"
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>

namespace {
bool valid(const QJsonObject &spec) {
    const auto events = spec["events"].toArray();
    const auto expect = spec["expect"].toObject();
    const auto end = expect["atMs"].toInt(-1);
    auto seed = spec["seed"].toInteger(-1);
    if (spec.size() != 6 || spec["schema"].toInt() != 1 || spec["clock"] != "manual"
        || !spec["scene"].isString() || seed < 0 || seed > 0xffffffffLL
        || events.isEmpty() || events.size() > 1000 || end < 0 || end > 60000
        || expect.size() < 2)
        return false;
    int previous = 0;
    for (auto value : events) {
        const auto event = value.toObject();
        const int time = event["ms"].toInt(-1);
        const auto key = event["key"].toString();
        if (event.size() != 3 || time < previous || time > end
            || (key != "file-A" && key != "file-B" && key != "file-C")
            || event["action"].toString().isEmpty())
            return false;
        previous = time;
    }
    return true;
}
}

int runManual(QQmlApplicationEngine &engine, const QString &source, const QString &destination, const QString &frames, bool film) {
    QFile input(source);
    if (!input.open(QIODevice::ReadOnly)) return 2;
    const auto bytes = input.read(256 * 1024 + 1);
    auto spec = QJsonDocument::fromJson(bytes).object();
    if (bytes.size() > 256 * 1024 || input.error() != QFile::NoError || !valid(spec)) {
        qCritical("Invalid MotionLab scenario");
        return 2;
    }
    if (!frames.isEmpty()) {
        if (film) {
            const auto scene = spec["scene"].toString();
            const auto duration = spec["expect"].toObject()["atMs"].toInt();
            if ((scene != "reverse" && scene != "menu" && scene != "resize")
                || duration < 1 || duration > 2000) return 4;
            spec.insert("film", true);
        } else if (spec["scene"] != "reverse") return 4;
        if (!QDir().mkdir(frames)) return 4;
        spec.insert("frames", frames);
    }
    bool warnings = false;
    const auto connection = QObject::connect(&engine, &QQmlEngine::warnings, [&] { warnings = true; });
    engine.loadFromModule("Hics.MotionLab", "Scenarios");
    QString json;
    auto window = engine.rootObjects().value(0);
    const bool invoked = window && QMetaObject::invokeMethod(window, "runManual",
        Qt::DirectConnection, Q_RETURN_ARG(QString, json), Q_ARG(QString, QString::fromUtf8(QJsonDocument(spec).toJson(QJsonDocument::Compact))));
    QObject::disconnect(connection);
    auto report = QJsonDocument::fromJson(json.toUtf8()).object();
    const auto actual = report["actual"].toObject();
    if (!invoked || warnings || actual.isEmpty()) {
        qCritical("Scenario could not be executed");
        return 3;
    }
    const auto expect = spec["expect"].toObject();
    QJsonArray mismatches;
    for (auto it = expect.begin(); it != expect.end(); ++it)
        if (it.key() != "atMs" && actual.value(it.key()) != it.value())
            mismatches.append(it.key());
    report.insert("mismatches", mismatches);
    report.insert("passed", mismatches.isEmpty());
    QFile output(destination);
    const auto result = QJsonDocument(report).toJson(QJsonDocument::Compact);
    if (!output.open(QIODevice::WriteOnly | QIODevice::NewOnly)
        || output.write(result) != result.size() || !output.flush()) {
        qCritical() << destination << output.errorString();
        return 4;
    }
    return mismatches.isEmpty() ? 0 : 5;
}
