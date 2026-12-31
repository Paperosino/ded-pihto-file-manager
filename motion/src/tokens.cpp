#include "theme.h"
#include <QDebug>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QSet>
#include <cmath>
#include <limits>

namespace {
const QStringList profiles{"feedback", "compact", "spatial", "expansive", "settle"};
constexpr double maximum = std::numeric_limits<float>::max();

bool reject(const QString &path, const QString &reason) {
    qWarning().noquote() << "MotionTheme tokens" << path.left(96).simplified() << reason;
    return false;
}

bool fields(const QJsonObject &object, const QStringList &names, const QString &prefix) {
    for (const auto &name : names)
        if (!object.contains(name))
            return reject(prefix + name, "missing");
    for (const auto &key : object.keys())
        if (!names.contains(key))
            return reject(prefix + key, "unknown");
    return true;
}

const QRegularExpression member(R"rx(("(?:[^"\\]|\\.)*")\s*:)rx");

QString syntaxLocation(const QByteArray &bytes, qsizetype offset) {
    auto keys = member.globalMatch(QString::fromUtf8(bytes.left(offset)));
    QString key = "$";
    while (keys.hasNext())
        key = keys.next().captured(1);
    return key;
}

// QJsonDocument collapses repeated keys. Schema 1 has only numeric leaves,
// and its only repeated name is omega (a container in two distinct scopes).
bool uniqueKeys(const QString &json) {
    auto matches = member.globalMatch(json);
    QSet<QString> seen;
    int omega = 0;
    while (matches.hasNext()) {
        const auto key = matches.next().captured(1);
        const auto decoded = QJsonDocument::fromJson(("{" + key + ":0}").toUtf8()).object().keys();
        if (decoded.isEmpty())
            return reject("$", "invalid key");
        const auto &name = decoded.first();
        if (name == "omega" && ++omega == 2)
            continue;
        if (seen.contains(name))
            return reject(name, "duplicate");
        seen.insert(name);
    }
    return true;
}
}

QString MotionTheme::exportTokens() const {
    const QJsonObject bounds{{"exclusiveMinimum", 0}, {"maximum", maximum}};
    const QJsonObject object{{"schema", 1}, {"ranges", QJsonObject{{"omega", bounds}}},
                             {"omega", QJsonObject::fromVariantMap(omega())}};
    return QString::fromUtf8(QJsonDocument(object).toJson(QJsonDocument::Compact));
}

bool MotionTheme::importTokens(const QString &json) {
    if (json.size() > 65536)
        return reject("$", "document too large");
    QJsonParseError error;
    const auto bytes = json.toUtf8();
    const auto doc = QJsonDocument::fromJson(bytes, &error);
    if (error.error != QJsonParseError::NoError)
        return reject(syntaxLocation(bytes, error.offset), QStringLiteral("JSON byte %1: %2").arg(error.offset).arg(error.errorString()));
    if (!doc.isObject())
        return reject("$", "expected object");
    const auto root = doc.object();
    if (!fields(root, {"schema", "omega", "ranges"}, ""))
        return false;
    if (root.value("schema") != QJsonValue(1))
        return reject("schema", "expected 1");
    const auto ranges = root.value("ranges").toObject();
    const auto bounds = ranges.value("omega").toObject();
    const auto values = root.value("omega").toObject();
    if (!fields(ranges, {"omega"}, "ranges.")
        || !fields(bounds, {"exclusiveMinimum", "maximum"}, "ranges.omega.")
        || !fields(values, profiles, "omega.") || !uniqueKeys(json))
        return false;
    if (bounds.value("exclusiveMinimum") != QJsonValue(0))
        return reject("ranges.omega.exclusiveMinimum", "expected 0");
    if (bounds.value("maximum") != QJsonValue(maximum))
        return reject("ranges.omega.maximum", "unsupported range");
    QVariantMap candidate;
    for (const auto &key : profiles) {
        const auto entry = values.value(key);
        const auto number = entry.toDouble();
        if (!entry.isDouble() || !std::isfinite(number) || number <= 0 || number > maximum)
            return reject("omega." + key, "expected positive finite frequency in range");
        candidate.insert(key, number);
    }
    setFrequencies(candidate);
    return true;
}
