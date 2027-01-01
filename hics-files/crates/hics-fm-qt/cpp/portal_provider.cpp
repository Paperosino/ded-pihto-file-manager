#include "portal_provider.h"

#include <QCoreApplication>
#include <QDBusArgument>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusMetaType>
#include <QMimeDatabase>
#include <QRegularExpression>
#include <QSortFilterProxyModel>
#include <QUrl>
#include <QUuid>

#include "portal_parent.inc"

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

using Rule = QPair<uint, QString>;
using Group = QPair<QString, QList<Rule>>;

bool readGroup(const QDBusArgument& arg, QVariantList& groups)
{
    Group group;
    arg.beginStructure();
    arg >> group.first;
    arg.beginArray();
    while (!arg.atEnd() && group.second.size() < 64) {
        Rule rule;
        arg >> rule;
        const auto& pattern = rule.second;
        if (rule.first > 1 || pattern.isEmpty() || !safeText(pattern, 255)) return false;
        if (rule.first == 0) {
            if (pattern.contains('/') || !QRegularExpression(
                    QRegularExpression::wildcardToRegularExpression(pattern)).isValid()) return false;
        } else {
            static const QRegularExpression mime(
                QStringLiteral("^[a-zA-Z0-9!#$&^_.+-]+/([a-zA-Z0-9!#$&^_.+-]+|[*])$"));
            if (!mime.match(pattern).hasMatch()) return false;
        }
        group.second.append(rule);
    }
    if (!arg.atEnd() || group.second.isEmpty() || group.first.trimmed().isEmpty()
        || !safeText(group.first, 128)) return false;
    arg.endArray();
    arg.endStructure();
    groups.append(QVariant::fromValue(group));
    return true;
}

class FileGroups final : public QSortFilterProxyModel {
public:
    FileGroups(QAbstractItemModel* source, const Group& group) : QSortFilterProxyModel(source) {
        const auto roles = source->roleNames();
        directory = roles.key("isDirectory", -1);
        uri = roles.key("entryUri", -1);
        mime = roles.key("mime", -1);
        for (const auto& rule : group.second) {
            if (rule.first == 0)
                patterns.emplaceBack(QRegularExpression::wildcardToRegularExpression(rule.second));
            else types.append(rule.second);
        }
        setSourceModel(source);
    }

protected:
    bool filterAcceptsRow(int row, const QModelIndex& parent) const override {
        const auto idx = sourceModel()->index(row, 0, parent);
        if (idx.data(directory).toBool()) return true;
        const auto name = QUrl(idx.data(uri).toString()).fileName();
        for (const auto& re : patterns)
            if (re.match(name).hasMatch()) return true;
        if (types.isEmpty()) return false;
        auto type = idx.data(mime).toString();
        if (type.isEmpty() || type == "application/octet-stream")
            type = db.mimeTypeForFile(name, QMimeDatabase::MatchExtension).name();
        for (const auto& wanted : types)
            if (wanted == type || (wanted.endsWith("/*") && type.startsWith(wanted.chopped(1))))
                return true;
        return false;
    }
private:
    int directory, uri, mime;
    QList<QRegularExpression> patterns;
    QStringList types;
    QMimeDatabase db;
};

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
    QVariantList groups, current;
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
            if (value.metaType() != QMetaType::fromType<QDBusArgument>()) return {};
            const auto arg = value.value<QDBusArgument>();
            if (arg.currentSignature() != "a(sa(us))") return {};
            arg.beginArray();
            while (!arg.atEnd()) {
                if (groups.size() >= 32 || !readGroup(arg, groups)) return {};
            }
            arg.endArray();
        } else if (key == "current_filter") {
            if (value.metaType() != QMetaType::fromType<QDBusArgument>()) return {};
            const auto arg = value.value<QDBusArgument>();
            if (arg.currentSignature() != "(sa(us))" || !readGroup(arg, current)) return {};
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
    if (groups.isEmpty()) groups = current;
    QStringList labels;
    int selected = current.isEmpty() ? 0 : -1;
    for (const auto& value : groups) {
        const auto group = value.value<Group>();
        if (!current.isEmpty() && group == current.first().value<Group>()) selected = labels.size();
        labels.append(group.first);
    }
    if (selected < 0) return {};
    return {{"groups", groups}, {"labels", labels}, {"selected", selected}, {"token", QUuid::createUuid().toString(QUuid::Id128)},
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
    if (QGuiApplication::platformName().startsWith("wayland"))
        m_parent = new PortalParent(this);
    qDBusRegisterMetaType<Rule>();
    qDBusRegisterMetaType<QList<Rule>>();
    qDBusRegisterMetaType<Group>();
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
    if (m_parent && m_handle.isEmpty()) m_parent->reset();
}

void PortalProvider::complete(uint response, const QVariantMap& results)
{
    if (m_handle.isEmpty()) return;
    const auto reply = m_call.createReply({response, results});
    clearRequest();
    m_bus.send(reply);
}

QAbstractItemModel* PortalProvider::filtered(QAbstractItemModel* source, int selected)
{
    const auto groups = m_request.value("groups").toList();
    if (!source || selected < 0 || selected >= groups.size()) return nullptr;
    if (m_filtered) m_filtered->deleteLater();
    m_filtered = new FileGroups(source, groups.at(selected).value<Group>());
    return m_filtered;
}

void PortalProvider::finish(QString token, QStringList uris, bool cancelled, int selected)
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
    QVariantMap results{{"uris", uris}};
    const auto groups = m_request.value("groups").toList();
    if (!groups.isEmpty()) {
        if (selected < 0 || selected >= groups.size()) return complete(2);
        results.insert("current_filter", groups.at(selected));
    }
    complete(0, results);
}
} // namespace hics
