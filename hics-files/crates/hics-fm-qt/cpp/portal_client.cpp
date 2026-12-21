#include "portal_client.h"
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusUnixFileDescriptor>
#include <QDBusVariant>
#include <QUuid>
#include <limits>

namespace hics {
namespace {
const QString service = QStringLiteral("org.freedesktop.portal.Desktop");
const QString requestInterface = QStringLiteral("org.freedesktop.portal.Request");
}
PortalClient::PortalClient(QObject* parent) : QObject(parent),
    m_bus(QDBusConnection::sessionBus()),
    m_service(service, m_bus, QDBusServiceWatcher::WatchForOwnerChange, this) {
    m_timeout.setSingleShot(true);
    m_timeout.setInterval(120000);
    connect(&m_timeout, &QTimer::timeout, this, [this] {
        close_request(m_path);
        fail(tr("Opening the file timed out"));
    });
    connect(&m_service, &QDBusServiceWatcher::serviceOwnerChanged, this,
        [this](const QString&, const QString& previous, const QString&) {
            if (m_busy && !previous.isEmpty()) fail(tr("The file opening service stopped"));
        });
}
PortalClient::~PortalClient() {
    disconnect_request();
    close_request(m_path);
}
void PortalClient::clear_portal_error() {
    if (m_error.isEmpty()) return;
    m_error.clear();
    emit portalErrorChanged();
}
void PortalClient::close_request(const QString& path) {
    if (path.isEmpty() || !m_bus.isConnected()) return;
    auto message = QDBusMessage::createMethodCall(service, path, requestInterface, QStringLiteral("Close"));
    message.setAutoStartService(false);
    m_bus.asyncCall(message, 1000);
}
void PortalClient::disconnect_request() {
    if (!m_receiver) return;
    m_bus.disconnect(service, m_path, requestInterface, QStringLiteral("Response"),
        m_receiver, SLOT(received(uint,QVariantMap)));
    m_receiver->deleteLater();
    m_receiver = nullptr;
}
bool PortalClient::subscribe() {
    auto* receiver = new PortalResponseReceiver(m_serial, this);
    m_receiver = receiver;
    connect(receiver, &PortalResponseReceiver::responseReceived, this, [this, receiver](quint64 serial, uint response) {
        if (receiver != m_receiver || serial != m_serial || !m_busy) return;
        portal_response(response, {});
    });
    if (m_bus.connect(service, m_path, requestInterface, QStringLiteral("Response"),
        receiver, SLOT(received(uint,QVariantMap)))) return true;
    receiver->deleteLater(); m_receiver = nullptr;
    return false;
}
void PortalClient::cancel_portal() {
    if (m_serial != std::numeric_limits<quint64>::max()) ++m_serial;
    m_timeout.stop();
    m_pendingOpen = QDBusMessage{};
    disconnect_request();
    close_request(m_path);
    m_path.clear();
    if (m_busy) { m_busy = false; emit portalBusyChanged(); }
}
void PortalClient::finish(uint response, const QString& error) {
    if (!m_busy) return;
    m_timeout.stop();
    m_pendingOpen = QDBusMessage{};
    disconnect_request();
    m_path.clear();
    m_error = error;
    m_busy = false;
    emit portalErrorChanged();
    emit portalBusyChanged();
    emit portalFinished(response);
}
void PortalClient::fail(const QString& error) {
    if (m_busy) finish(2, error);
    else { m_error = error; emit portalErrorChanged(); }
}
void PortalClient::portal_response(uint response, const QVariantMap&) {
    if (!m_busy) return;
    if (response == 0 || response == 1) finish(response);
    else fail(tr("Could not open the file in the application"));
}
bool PortalClient::start_portal(int descriptor, bool ask, bool writable, bool localFallback) {
    m_localFallback = localFallback;
    cancel_portal();
    clear_portal_error();
    if (m_serial == std::numeric_limits<quint64>::max()) { fail(tr("The request counter is exhausted")); return false; }
    if (!m_bus.isConnected() || !(m_bus.connectionCapabilities() & QDBusConnection::UnixFileDescriptorPassing)) {
        if (localFallback) { QTimer::singleShot(0,this,[this,serial=m_serial]{ if(serial==m_serial) emit portalUnavailable(); }); return false; }
        fail(tr("The file opening service is unavailable")); return false;
    }
    const QDBusUnixFileDescriptor file(descriptor); // Qt duplicates; caller retains ownership.
    if (!file.isValid()) { fail(tr("Could not transfer the file descriptor")); return false; }
    auto sender = m_bus.baseService();
    sender.remove(':'); sender.replace('.', '_');
    auto token = QStringLiteral("hics_files_") + QUuid::createUuid().toString(QUuid::WithoutBraces).remove('-');
    m_path = QStringLiteral("/org/freedesktop/portal/desktop/request/") + sender + '/' + token;
    if (!subscribe()) {
        m_path.clear(); fail(tr("Could not subscribe to the file opening service response")); return false;
    }
    m_busy = true;
    emit portalBusyChanged();
    m_timeout.start();
    const auto serial = m_serial;
    auto message = QDBusMessage::createMethodCall(service, QStringLiteral("/org/freedesktop/portal/desktop"),
        QStringLiteral("org.freedesktop.portal.OpenURI"), QStringLiteral("OpenFile"));
    const QVariantMap options{{"handle_token",token},{"ask",ask},{"writable",writable}};
    message << QString{} << QVariant::fromValue(file) << options;
    m_pendingOpen = message;
    if (!ask) send_open(m_pendingOpen, serial);
    else {
        auto version = QDBusMessage::createMethodCall(service, QStringLiteral("/org/freedesktop/portal/desktop"),
            QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
        version << QStringLiteral("org.freedesktop.portal.OpenURI") << QStringLiteral("version");
        auto* check = new QDBusPendingCallWatcher(m_bus.asyncCall(version,10000),this);
        connect(check,&QDBusPendingCallWatcher::finished,this,[this,serial](QDBusPendingCallWatcher* check) {
            const QDBusPendingReply<QDBusVariant> reply = *check;
            check->deleteLater();
            if (serial != m_serial || !m_busy) return;
            if (reply.isError()) { fail(tr("Could not check whether application selection is supported")); return; }
            const auto value = reply.value().variant();
            if (value.metaType().id() != QMetaType::UInt || value.toUInt() < 3) {
                fail(tr("The service does not support application selection")); return;
            }
            send_open(m_pendingOpen,serial);
        });
    }
    return true;
}
void PortalClient::send_open(const QDBusMessage& message, quint64 serial) {
    auto* watcher = new QDBusPendingCallWatcher(m_bus.asyncCall(message, 10000), this);
    m_pendingOpen = QDBusMessage{};
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, serial](QDBusPendingCallWatcher* watcher) {
        const QDBusPendingReply<QDBusObjectPath> reply = *watcher;
        watcher->deleteLater();
        if (serial != m_serial || !m_busy) {
            if (serial != m_serial && !reply.isError()) close_request(reply.value().path());
            return;
        }
        if (m_localFallback && reply.isError() && (reply.error().type()==QDBusError::ServiceUnknown ||
                                reply.error().name()==QStringLiteral("org.freedesktop.DBus.Error.NameHasNoOwner"))) {
            cancel_portal();
            emit portalUnavailable();
            return;
        }
        //: %1 is diagnostic detail supplied by the operation or system service.
        if (reply.isError()) { fail(tr("File opening service: %1").arg(reply.error().message())); return; }
        const auto actual = reply.value().path();
        if (!actual.startsWith(QStringLiteral("/org/freedesktop/portal/desktop/request/"))) {
            fail(tr("The file opening service returned an invalid request ID")); return;
        }
        if (actual != m_path) {
            disconnect_request();
            m_path = actual;
            if (!subscribe()) { close_request(m_path); fail(tr("Could not subscribe to the file opening service response")); return; }
        }
        if (m_busy && serial == m_serial) emit portalRequestReady(m_path);
    });
}
}

#include <QWindow>
#include <QtWaylandClient/private/qwaylandwindow_p.h>

// Hand the caller's single-use token to the shell surface. Never request a
// fresh token from an unrelated input event in this process.
void hics::PortalClient::presentDesktopRequest(QObject *target, const QString &token) {
    auto *window = qobject_cast<QWindow *>(target);
    if (!window) return;
    if (token.isEmpty() || token.size() > 4096 || token.trimmed().isEmpty()) {
        window->alert(3000);
        return;
    }
    if (window->visibility() == QWindow::Minimized) window->showNormal();
    else if (!window->isVisible()) window->show();
    auto *native = dynamic_cast<QtWaylandClient::QWaylandWindow *>(window->handle());
    if (!native || !native->wlSurface()) {
        window->alert(3000);
        return;
    }
    native->setXdgActivationToken(token);
    window->requestActivate();
}
