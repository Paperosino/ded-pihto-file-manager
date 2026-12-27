#include "portal_provider.h"

#include <QCoreApplication>
#include <QDBusArgument>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QUrl>
#include <QUuid>

namespace hics {
namespace {
const QString service = QStringLiteral("org.freedesktop.impl.portal.desktop.hicsfiles");
const QString desktop = QStringLiteral("org.freedesktop.portal.Desktop");
const QString root = QStringLiteral("/org/freedesktop/portal/desktop");
const QString chooser = QStringLiteral("org.freedesktop.impl.portal.FileChooser");
const QString requestInterface = QStringLiteral("org.freedesktop.impl.portal.Request");

bool safeText(const QString& value, qsizetype max)
{
    if (value.size() > max || !value.isValidUtf16()) return false;
    for (const auto c : value) {
        if (c.category() == QChar::Other_Control || c.category() == QChar::Separator_Line
            || c.category() == QChar::Separator_Paragraph || c.unicode() == 0x061c
            || c.unicode() == 0x200e || c.unicode() == 0x200f
            || (c.unicode() >= 0x202a && c.unicode() <= 0x202e)
            || (c.unicode() >= 0x2066 && c.unicode() <= 0x2069)) return false;
    }
    return true;
}

bool validName(const QString& name)
{
    return !name.trimmed().isEmpty() && name != "." && name != ".." && !name.contains('/')
        && safeText(name, 255) && name.toUtf8().size() <= 255;
}

bool emptyArray(const QVariant& value, const QString& signature)
{
    if (value.metaType() != QMetaType::fromType<QDBusArgument>()) return false;
    const auto arg = value.value<QDBusArgument>();
    if (arg.currentSignature() != signature) return false;
    arg.beginArray();
    const bool empty = arg.atEnd();
    arg.endArray();
    return empty;
}

// Path hints are not grants. Never stat, resolve links or open them here.
bool pathHint(const QVariant& option, QString* value)
{
    if (option.typeId() != QMetaType::QByteArray) return false;
    auto bytes = option.toByteArray();
    if (bytes.size() > 4096 || !bytes.startsWith('/') || !bytes.endsWith('\0')) return false;
    bytes.chop(1);
    *value = QString::fromUtf8(bytes);
    return value->toUtf8() == bytes && safeText(*value, 4095)
        && !value->split('/').contains("..");
}

QVariantMap decode(const QDBusMessage& call)
{
    const auto args = call.arguments();
    const auto options = qdbus_cast<QVariantMap>(args.at(4));
    const bool save = call.member() == "SaveFile";
    if (call.member() == "SaveFiles" || options.size() > 16) return {};
    const auto app = args.at(1).toString();
    const auto parent = args.at(2).toString();
    const auto title = args.at(3).toString();
    if (!safeText(app, 255) || !safeText(parent, 512) || !safeText(title, 512)) return {};

    QString folder, file, name, label;
    for (auto it = options.cbegin(); it != options.cend(); ++it) {
        const auto& key = it.key();
        const auto& value = it.value();
        if (key == "modal" || (!save && (key == "multiple" || key == "directory"))) {
            if (value.typeId() != QMetaType::Bool) return {};
        } else if (key == "accept_label") {
            if (value.typeId() != QMetaType::QString) return {};
            label = value.toString();
            if (!safeText(label, 96)) return {};
        } else if (key == "current_folder") {
            if (!pathHint(value, &folder)) return {};
        } else if (save && key == "current_file") {
            if (!pathHint(value, &file)) return {};
        } else if (save && key == "current_name") {
            if (value.typeId() != QMetaType::QString || !validName(value.toString())) return {};
            name = value.toString();
        } else if (key == "filters") {
            if (!emptyArray(value, QStringLiteral("a(sa(us))"))) return {};
        } else if (key == "choices") {
            if (!emptyArray(value, QStringLiteral("a(ssa(ss)s)"))) return {};
        } else {
            // Unsupported controls must not disappear behind a successful reply.
            return {};
        }
    }
    if (!file.isEmpty()) {
        const auto slash = file.lastIndexOf('/');
        const auto leaf = file.mid(slash + 1);
        if (!validName(leaf)) return {};
        if (name.isEmpty()) name = leaf;
        if (folder.isEmpty()) folder = file.left(slash + 1);
    }
    const bool directory = options.value("directory").toBool();
    const bool multiple = options.value("multiple").toBool();
    if (multiple && directory) return {};
    return {{"token", QUuid::createUuid().toString(QUuid::Id128)},
            {"appId", app}, {"parentWindow", parent}, {"title", title},
            {"modal", options.value("modal", true)}, {"directory", directory},
            {"multiple", multiple}, {"save", save}, {"acceptLabel", label},
            {"currentName", name}, {"currentFolder", folder.isEmpty() ? QString{} :
                QUrl::fromLocalFile(folder).toString(QUrl::FullyEncoded)}};
}

bool normalize(QStringList& uris, bool save)
{
    qsizetype budget = 4 * 1024 * 1024;
    if (uris.isEmpty() || uris.size() > 4096) return false;
    for (auto& raw : uris) {
        if (!raw.startsWith("file:///") || raw.size() > 65536) return false;
        const auto url = QUrl::fromEncoded(raw.toUtf8(), QUrl::StrictMode);
        if (!url.isValid() || !url.isLocalFile() || !url.authority().isEmpty()
            || url.hasQuery() || url.hasFragment()) return false;
        const auto encoded = url.path(QUrl::FullyEncoded);
        if (encoded.contains("%00") || encoded.contains("%2F", Qt::CaseInsensitive)) return false;
        const auto parts = encoded.split('/');
        if (parts.contains(".") || parts.contains("..")) return false;
        if (save && !validName(url.fileName())) return false;
        raw = url.toString(QUrl::FullyEncoded);
        budget -= raw.size();
        if (budget < 0) return false;
    }
    return true;
}
} // namespace

QString PortalProvider::saveUri(const QString& folder, const QString& name) const
{
    if (!validName(name)) return {};
    QStringList paths{folder};
    if (!normalize(paths, false)) return {};
    auto result = paths.first();
    if (!result.endsWith('/')) result += '/';
    return result + QString::fromLatin1(QUrl::toPercentEncoding(name));
}

PortalProvider::PortalProvider(QObject* parent)
    : QDBusVirtualObject(parent), m_bus(QDBusConnection::sessionBus()),
      m_desktop(desktop, m_bus, QDBusServiceWatcher::WatchForOwnerChange, this)
{
    m_timeout.setSingleShot(true);
    m_timeout.setInterval(15 * 60 * 1000);
    connect(&m_timeout, &QTimer::timeout, this, [this] { complete(2); });
    connect(&m_desktop, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString&, const QString&, const QString& owner) {
        m_ownerChanged = true;
        m_owner = owner;
        if (!m_handle.isEmpty() && owner != m_call.service()) clearRequest();
    });
}

PortalProvider::~PortalProvider()
{
    if (!m_running) return;
    if (!m_handle.isEmpty()) {
        m_bus.send(m_call.createReply({2u, QVariantMap{}}));
        m_bus.unregisterObject(m_handle);
    }
    m_bus.unregisterObject(root);
    m_bus.unregisterService(service);
}

void PortalProvider::busLost()
{
    // A disconnected service cannot complete a grant or receive a new request.
    // Bypass the window's normal close veto, which only cancels one picker.
    QCoreApplication::exit(0);
}

bool PortalProvider::start()
{
    if (m_running || !m_bus.isConnected() || !m_bus.registerVirtualObject(root, this)) return false;
    if (!m_bus.connect(QString{}, QStringLiteral("/org/freedesktop/DBus/Local"),
                       QStringLiteral("org.freedesktop.DBus.Local"), QStringLiteral("Disconnected"),
                       this, SLOT(busLost()))) {
        m_bus.unregisterObject(root);
        return false;
    }
    // Install the owner watch before the snapshot. Do not let a late snapshot
    // restore an owner which has already lost the Desktop name.
    auto query = QDBusMessage::createMethodCall("org.freedesktop.DBus", "/org/freedesktop/DBus",
                                                "org.freedesktop.DBus", "GetNameOwner");
    query << desktop;
    auto* snapshot = new QDBusPendingCallWatcher(m_bus.asyncCall(query, 3000), this);
    connect(snapshot, &QDBusPendingCallWatcher::finished, this, [this, snapshot] {
        QDBusPendingReply<QString> reply = *snapshot;
        if (!reply.isError() && !m_ownerChanged) m_owner = reply.value();
        snapshot->deleteLater();
    });
    m_running = m_bus.registerService(service);
    if (!m_running) m_bus.unregisterObject(root);
    return m_running;
}

QString PortalProvider::introspect(const QString& path) const
{
    if (path == m_handle)
        return QStringLiteral("<interface name=\"org.freedesktop.impl.portal.Request\"><method name=\"Close\"/></interface>");
    QString xml = QStringLiteral("<interface name=\"org.freedesktop.impl.portal.FileChooser\">");
    for (const auto& member : {"OpenFile", "SaveFile", "SaveFiles"}) {
        xml += QStringLiteral("<method name=\"%1\"><arg type=\"o\" direction=\"in\"/>"
                              "<arg type=\"s\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/>"
                              "<arg type=\"s\" direction=\"in\"/><arg type=\"a{sv}\" direction=\"in\"/>"
                              "<arg type=\"u\" direction=\"out\"/><arg type=\"a{sv}\" direction=\"out\"/>"
                              "</method>").arg(QString::fromLatin1(member));
    }
    return xml + QStringLiteral("</interface>");
}

bool PortalProvider::handleMessage(const QDBusMessage& call, const QDBusConnection& bus)
{
    if (call.type() != QDBusMessage::MethodCallMessage) return false;
    if (call.interface() == "org.freedesktop.DBus.Properties" && call.member() == "GetAll")
        return bus.send(call.createReply(QVariant(QVariantMap{})));
    const bool closing = call.path() == m_handle && call.interface() == requestInterface
        && call.member() == "Close" && call.signature().isEmpty();
    const bool choosing = call.path() == root && call.interface() == chooser
        && (call.member() == "OpenFile" || call.member() == "SaveFile" || call.member() == "SaveFiles");
    if (!closing && !choosing) return false;
    if (!m_running || m_owner.isEmpty() || call.service() != m_owner)
        return bus.send(call.createErrorReply(QDBusError::AccessDenied, "Desktop portal required"));
    if (closing) {
        bus.send(call.createReply());
        complete(1);
        return true;
    }
    if (call.signature() != "osssa{sv}")
        return bus.send(call.createErrorReply(QDBusError::InvalidArgs, "Invalid FileChooser signature"));
    const auto handle = call.arguments().first().value<QDBusObjectPath>().path();
    if (!m_handle.isEmpty() || !handle.startsWith(root + "/request/") || handle.size() > 512)
        return bus.send(call.createReply({2u, QVariantMap{}}));
    const auto next = decode(call);
    if (next.isEmpty() || !m_bus.registerVirtualObject(handle, this))
        return bus.send(call.createReply({2u, QVariantMap{}}));
    call.setDelayedReply(true);
    m_call = call;
    m_handle = handle;
    m_request = next;
    m_timeout.start();
    emit requestChanged();
    return true;
}

void PortalProvider::clearRequest()
{
    m_timeout.stop();
    m_bus.unregisterObject(m_handle);
    m_handle.clear();
    m_call = QDBusMessage{};
    m_request.clear();
    emit requestChanged();
}

void PortalProvider::complete(uint response, const QVariantMap& results)
{
    if (m_handle.isEmpty()) return;
    const auto reply = m_call.createReply({response, results});
    clearRequest();
    m_bus.send(reply);
}

void PortalProvider::finish(QString token, QStringList uris, bool cancelled)
{
    if (m_handle.isEmpty() || token != m_request.value("token").toString()) return;
    if (cancelled) {
        complete(1);
        return;
    }
    if ((!m_request.value("multiple").toBool() && uris.size() != 1)
        || !normalize(uris, m_request.value("save").toBool())) {
        complete(2);
        return;
    }
    complete(0, {{"uris", uris}});
}
} // namespace hics
