#include "portal_client.h"
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusUnixFileDescriptor>
#include <QDBusVariant>
#include <QUuid>
#include <QUrl>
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
    connect(receiver, &PortalResponseReceiver::responseReceived, this, [this, receiver](quint64 serial, uint response, const QVariantMap& results) {
        if (receiver != m_receiver || serial != m_serial || !m_busy) return;
        portal_response(response, results);
    });
    if (m_bus.connect(service, m_path, requestInterface, QStringLiteral("Response"),
        receiver, SLOT(received(uint,QVariantMap)))) return true;
    receiver->deleteLater(); m_receiver = nullptr;
    return false;
}
void PortalClient::cancel_portal() {
    m_choosing = false;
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
    const bool choosing = m_choosing;
    m_choosing = false;
    m_error = error;
    m_busy = false;
    emit portalErrorChanged();
    emit portalBusyChanged();
    if (!choosing) emit portalFinished(response);
}
void PortalClient::fail(const QString& error) {
    if (m_busy) finish(2, error);
    else { m_error = error; emit portalErrorChanged(); }
}
void PortalClient::chooseExternal(bool directory, const QString& title) {
    if (m_busy) return;
    cancel_portal();
    clear_portal_error();
    m_localFallback = false;
    if (!m_bus.isConnected() || m_serial == std::numeric_limits<quint64>::max()) {
        fail(tr("The file opening service is unavailable"));
        return;
    }
    auto sender = m_bus.baseService();
    sender.remove(':'); sender.replace('.', '_');
    const auto token = QStringLiteral("hics_files_") + QUuid::createUuid().toString(QUuid::WithoutBraces).remove('-');
    m_path = QStringLiteral("/org/freedesktop/portal/desktop/request/") + sender + '/' + token;
    if (!subscribe()) {
        m_path.clear();
        fail(tr("Could not subscribe to the file opening service response"));
        return;
    }
    m_choosing = true;
    m_directory = directory;
    m_busy = true;
    auto message = QDBusMessage::createMethodCall(service, QStringLiteral("/org/freedesktop/portal/desktop"),
        QStringLiteral("org.freedesktop.portal.FileChooser"), QStringLiteral("OpenFile"));
    message << QString{} << title << QVariantMap{{"handle_token",token},{"multiple",false},{"directory",directory},{"modal",true}};
    m_timeout.start();
    if (directory) {
        // FileChooser before version 3 silently ignores the directory option.
        m_pendingOpen = message;
        check_version(QStringLiteral("org.freedesktop.portal.FileChooser"), m_serial);
    } else send_open(message, m_serial);
    emit portalBusyChanged();
}

void PortalClient::portal_response(uint response, const QVariantMap& results) {
    if (!m_busy) return;
    if (m_choosing && response == 0) {
        const auto value = results.value(QStringLiteral("uris"));
        if (value.metaType().id() != QMetaType::QStringList) {
            fail(tr("Could not open the file in the application"));
            return;
        }
        const auto uris = value.toStringList();
        const auto raw = uris.value(0);
        if (uris.size() != 1 || raw.size() > 16384 ||
            !raw.startsWith("file:///", Qt::CaseInsensitive) || raw.startsWith("file:////", Qt::CaseInsensitive)) {
            fail(tr("Could not open the file in the application"));
            return;
        }
        const QUrl url(raw, QUrl::StrictMode);
        if (!url.isValid() || !url.isLocalFile() || !url.authority().isEmpty() ||
            url.hasQuery() || url.hasFragment() || !url.path().startsWith('/') ||
            raw.contains("%00") || raw.contains("%2f", Qt::CaseInsensitive) ||
            url.path().split('/').contains("..") || url.path().split('/').contains(".")) {
            fail(tr("Could not open the file in the application"));
            return;
        }
        const auto serial = m_serial;
        const bool directory = m_directory;
        finish(0);
        if (serial == m_serial)
            emit externalSelected(url.toString(QUrl::FullyEncoded), url.fileName(), directory);
        return;
    }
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
    else check_version(QStringLiteral("org.freedesktop.portal.OpenURI"), serial);
    return true;
}
void PortalClient::check_version(const QString& interface, quint64 serial) {
    auto version = QDBusMessage::createMethodCall(service, QStringLiteral("/org/freedesktop/portal/desktop"),
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
    version << interface << QStringLiteral("version");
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
