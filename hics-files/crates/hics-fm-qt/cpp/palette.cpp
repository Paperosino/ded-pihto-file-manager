#include "palette.h"
#include "palette_roles.h"
#include <QDebug>
#include <QtConcurrent/QtConcurrentRun>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
namespace {
QVariantMap readPalette(const QString& path) {
    QFile file(path);
    constexpr qint64 limit = 128 * 1024;
    if (!file.open(QIODevice::ReadOnly)) return hicsFallbackColours();
    const auto bytes = file.read(limit + 1);
    if (bytes.size() > limit) return {};
    QJsonParseError error;
    const auto document = QJsonDocument::fromJson(bytes, &error);
    if (error.error != QJsonParseError::NoError || !document.isObject()) return {};
    const auto object = document.object().value("colours").toObject();
    const auto fallback = hicsFallbackColours();
    static const QRegularExpression hex(QStringLiteral("^[0-9a-fA-F]{6}$"));
    QVariantMap result;
    // A truncated schema is not an atomic complete theme; retain the previous one.
    for (auto it = fallback.cbegin(); it != fallback.cend(); ++it) {
        if (!object.contains(it.key())) return {};
        const auto value = object.value(it.key()).toString();
        if (value.size() != 6 || !hex.match(value).hasMatch()) {
            qWarning() << "Invalid HICS palette role, using builtin:" << it.key();
            result.insert(it.key(), it.value());
        } else result.insert(it.key(), "#" + value);
    }
    return result;
}
}
HicsPalette::HicsPalette(QObject* parent) : QObject(parent) {
    auto state = qEnvironmentVariable("XDG_STATE_HOME");
    if (!QDir::isAbsolutePath(state)) state = QDir::homePath() + "/.local/state";
    m_path = state + "/hics/scheme.json";
    m_debounce.setSingleShot(true);
    m_debounce.setInterval(150);
    connect(&m_files, &QFileSystemWatcher::directoryChanged, this, [this] { m_debounce.start(); });
    connect(&m_files, &QFileSystemWatcher::fileChanged, this, [this] { m_debounce.start(); });
    connect(&m_debounce, &QTimer::timeout, this, &HicsPalette::reload);
    connect(&m_read, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        if (m_dirty) { m_dirty = false; reload(); return; }
        const auto next = m_read.result();
        if (!next.isEmpty() && next != m_colours) { m_colours = next; emit coloursChanged(); }
    });
    reload();
}
void HicsPalette::reload() {
    if (m_read.isRunning()) { m_dirty = true; return; }
    auto directory = QFileInfo(m_path).absolutePath();
    while (!QFileInfo::exists(directory)) {
        const auto parent = QFileInfo(directory).absolutePath();
        if (parent == directory) break;
        directory = parent;
    }
    const auto oldDirectories = m_files.directories();
    if (!oldDirectories.isEmpty()) m_files.removePaths(oldDirectories);
    m_files.addPath(directory);
    if (QFileInfo::exists(m_path) && !m_files.files().contains(m_path)) m_files.addPath(m_path);
    m_read.setFuture(QtConcurrent::run([path = m_path] { return readPalette(path); }));
}
