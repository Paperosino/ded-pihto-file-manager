#include "theme.h"
#include <QCoreApplication>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <iostream>

static QString diagnostic;
static void capture(QtMsgType type, const QMessageLogContext &, const QString &message) {
    if (type == QtWarningMsg)
        diagnostic = message;
}

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    MotionTheme base, source, receiver;
    base.setFrequencies({{"compact", 37}});
    source.setBase(&base);
    source.setFrequencies({{"feedback", 52}, {"settle", 31.5}});
    receiver.setFrequencies({{"spatial", 12}});
    receiver.setRestriction(MotionPolicy::Off);
    receiver.setAppearance({{"accent", "red"}});
    const auto json = source.exportTokens();
    const auto root = QJsonDocument::fromJson(json.toUtf8()).object();
    const auto omega = root.value("omega").toObject();
    if (root.value("schema") != 1 || omega.size() != 5 || omega["compact"] != 37
        || omega["feedback"] != 52 || omega["settle"] != 31.5 || omega["spatial"] != 25)
        return 1;
    QFile file(argv[1]);
    MotionTheme defaults;
    if (!file.open(QIODevice::ReadOnly) || !defaults.importTokens(QString::fromUtf8(file.readAll()))
        || defaults.exportTokens() != MotionTheme().exportTokens())
        return 2;
    int changes = 0;
    bool partial = false;
    QObject::connect(&receiver, &MotionTheme::changed, [&] {
        ++changes;
        partial |= receiver.omega() != source.omega();
    });
    const auto previous = receiver.exportTokens();
    int rejected = 0;
    auto invalid = [&](QString bad, QString field) {
        diagnostic.clear();
        const auto handler = qInstallMessageHandler(capture);
        const bool ok = receiver.importTokens(bad);
        qInstallMessageHandler(handler);
        if (ok || diagnostic.isEmpty() || !diagnostic.contains(field) || changes
            || receiver.exportTokens() != previous || receiver.frequencies().size() != 1) {
            std::cerr << "invalid case " << field.toStdString() << " got " << diagnostic.toStdString() << '\n';
            return false;
        }
        ++rejected;
        return true;
    };
    for (const auto &name : omega.keys()) {
        for (const auto &bad : {QJsonValue(0), QJsonValue(-1), QJsonValue(1e80), QJsonValue(true),
                               QJsonValue("13"), QJsonValue(), QJsonValue(QJsonValue::Undefined)}) {
            auto copy = root;
            auto values = omega;
            values.insert(name, bad);
            copy.insert("omega", values);
            if (!invalid(QString::fromUtf8(QJsonDocument(copy).toJson()), "omega." + name))
                return 3;
        }
    }
    if (!invalid(QString(json).replace("\"schema\":1", "\"schema\":2"), "schema")
        || !invalid(QString(json).replace("\"exclusiveMinimum\":0", "\"exclusiveMinimum\":-1"), "ranges.omega.exclusiveMinimum")
        || !invalid(QString(json).replace("\"maximum\":", "\"maximum\":-"), "ranges.omega.maximum")
        || !invalid(QString(json).replace("\"settle\":", "\"extra\":2,\"settle\":"), "omega.extra")
        || !invalid(QString(json).replace("\"settle\":", "\"settle\":0,\"settle\":"), "settle")
        || !invalid(QString(json).replace("\"settle\":", "\"se\\u0074tle\":0,\"settle\":"), "settle")
        || !invalid("{\"omega\":{\"settle\":NaN}}", "settle")
        || !invalid(QString(65537, ' '), "$"))
        return 4;
    if (!receiver.importTokens(json) || changes != 1 || partial || receiver.exportTokens() != json
        || !receiver.importTokens(json) || changes != 1 || receiver.restriction() != MotionPolicy::Off
        || receiver.style().value("accent") != "red")
        return 5;
    std::cout << "PASS token roundtrip, " << rejected << " rejected, one atomic update\n";
}
