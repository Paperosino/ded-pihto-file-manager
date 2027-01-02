#include "palette.h"
#include "palette_display.h"
#include <QDebug>
#include <QScopeGuard>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <QtConcurrent/QtConcurrentRun>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
namespace {
QVariantMap readPalette(const QString& path) {
    // Opening a FIFO as a QFile would block a worker forever.
    const int fd = ::open(QFile::encodeName(path).constData(), O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return {{"fallback", true}};
    const auto closeFd = qScopeGuard([fd] { ::close(fd); });
    struct stat info{};
    if (::fstat(fd, &info) || !S_ISREG(info.st_mode)) return {{"fallback", true}};
    QFile file;
    constexpr qint64 limit = 128 * 1024;
    if (!file.open(fd, QIODevice::ReadOnly)) return {{"fallback", true}};
    const auto bytes = file.read(limit + 1);
    if (file.error() != QFileDevice::NoError || bytes.size() > limit || bytes.size() != info.st_size) return {};
    QJsonParseError error;
    const auto document = QJsonDocument::fromJson(bytes, &error);
    if (error.error != QJsonParseError::NoError || !document.isObject()) return {};
    const auto object = document.object().value("colours").toObject();
    const auto fallback = hicsFallbackColours();
    const auto compact = [](const QJsonObject& values) {
        return values.contains("background") && values.contains("foreground") && values.contains("accent")
            && !values.contains("surface") && !values.contains("primary");
    };
    if (compact(object) || (!document.object().contains("colours") && compact(document.object())))
        return {{"fallback", true}};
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
QString HicsPalette::schemePath(const QString& state) {
    return state + "/hics/scheme.json";
}
HicsPalette::HicsPalette(QObject* parent) : QObject(parent) {
    // A previous HICS login may leave a valid scheme on another desktop.
    auto desktops = qEnvironmentVariable("XDG_CURRENT_DESKTOP").split(':', Qt::SkipEmptyParts);
    if (desktops.isEmpty())
        desktops.append(qEnvironmentVariable("XDG_SESSION_DESKTOP"));
    m_shellSession = desktops.contains(QStringLiteral("hics"), Qt::CaseInsensitive);
    auto state = qEnvironmentVariable("XDG_STATE_HOME");
    if (!QDir::isAbsolutePath(state)) {
        const auto home = QDir::homePath();
        state = QDir::isAbsolutePath(home) ? home + "/.local/state" : QString();
    }
    if (!state.isEmpty()) m_path = schemePath(state);
    m_debounce.setSingleShot(true);
    m_debounce.setInterval(150);
    m_debounce.setTimerType(Qt::PreciseTimer);
    connect(&m_files, &QFileSystemWatcher::directoryChanged, this, [this] { m_debounce.start(); });
    connect(&m_files, &QFileSystemWatcher::fileChanged, this, [this] { m_debounce.start(); });
    connect(&m_debounce, &QTimer::timeout, this, &HicsPalette::reload);
    connect(&m_read, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        // A newer filesystem event supersedes the in-flight snapshot.
        m_reading = false;
        if (m_debounce.isActive()) { m_dirty = false; return; }
        if (m_dirty) { m_dirty = false; reload(); return; }
        auto next = m_read.result();
        if (next.isEmpty()) return;
        const bool saved = !next.contains("fallback");
        if (!saved) next = hicsFallbackColours();
        if (saved != m_saved || next != m_colours) { m_saved = saved; m_colours = next; emit coloursChanged(); }
    });
    if (!m_path.isEmpty()) reload();
}
void HicsPalette::reload() {
    if (m_path.isEmpty()) return;
    if (m_reading) { m_dirty = true; return; }
    m_reading = true;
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
