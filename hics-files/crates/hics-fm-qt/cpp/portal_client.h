#pragma once
#include <QObject>
#include <QString>
#include <QVariantMap>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QTimer>

namespace hics {
// Thin OpenFile client; callers provide a checked regular-file descriptor, never an Exec command.
class PortalResponseReceiver final : public QObject {
    Q_OBJECT
public:
    PortalResponseReceiver(quint64 serial, QObject* parent) : QObject(parent), m_serial(serial) {}
public slots:
    void received(uint response, const QVariantMap&) { emit responseReceived(m_serial, response); }
signals:
    void responseReceived(quint64 serial, uint response);
private:
    quint64 m_serial;
};
class PortalClient : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool portalBusy READ portalBusy NOTIFY portalBusyChanged)
    Q_PROPERTY(QString portalError READ portalError NOTIFY portalErrorChanged)
public:
    explicit PortalClient(QObject* parent = nullptr);
    ~PortalClient() override;
    Q_INVOKABLE void presentDesktopRequest(QObject *target, const QString &token);
    bool portalBusy() const { return m_busy; }
    QString portalError() const { return m_error; }
    bool start_portal(int descriptor, bool ask, bool writable, bool localFallback);
    void cancel_portal();
    void clear_portal_error();
signals:
    void portalUnavailable();
    void portalBusyChanged();
    void portalErrorChanged();
    void portalFinished(uint response);
    void portalRequestReady(const QString& path);
private slots:
    void portal_response(uint response, const QVariantMap& results);
private:
    void disconnect_request();
    bool subscribe();
    void send_open(const QDBusMessage& message, quint64 serial);
    void close_request(const QString& path);
    void fail(const QString& error);
    void finish(uint response, const QString& error = {});
    QDBusConnection m_bus;
    QDBusServiceWatcher m_service;
    QTimer m_timeout;
    QString m_path;
    QDBusMessage m_pendingOpen;
    QString m_error;
    quint64 m_serial = 0;
    bool m_busy = false;
    bool m_localFallback = false;
    PortalResponseReceiver* m_receiver = nullptr;
};
}
