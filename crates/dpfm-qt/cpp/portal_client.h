#pragma once
#include <QObject>
#include <QString>
#include <QVariantMap>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QTimer>

#include <QProcess>
namespace hics {
int portal_worker(bool ask, bool writable, bool email);
// Thin OpenFile client; callers provide a checked regular-file descriptor, never an Exec command.
class PortalResponseReceiver final : public QObject {
    Q_OBJECT
public:
    PortalResponseReceiver(quint64 serial, QObject* parent) : QObject(parent), m_serial(serial) {}
public slots:
    void received(uint response, const QVariantMap& results) { emit responseReceived(m_serial, response, results); }
signals:
    void responseReceived(quint64 serial, uint response, const QVariantMap& results);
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
    Q_INVOKABLE void chooseExternal(bool directory, const QString& title);
    bool portalBusy() const { return m_busy; }
    QString portalError() const { return m_error; }
    bool start_portal(int descriptor, bool ask, bool writable, bool localFallback);
    bool compose_mail(int descriptor, const QString& recipient);
    void cancel_portal();
    void clear_portal_error();
signals:
    void externalSelected(const QString& uri, const QString& name, bool directory);
    void portalUnavailable();
    void portalBusyChanged();
    void portalErrorChanged();
    void portalFinished(uint response);
    void portalRequestReady(const QString& path);
private slots:
    void portal_response(uint response, const QVariantMap& results);
private:
    QProcess *m_worker = nullptr;
    void stop_worker();
    bool start_worker(int fd, bool ask, bool writable, const QString& recipient = {});
    bool start_request(int descriptor, bool ask, bool writable, bool localFallback, const QString& recipient);
    void disconnect_request();
    bool subscribe();
    void check_version(const QString& interface, quint64 serial);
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
    bool m_choosing = false;
    bool m_directory = false;
    bool m_localFallback = false;
    PortalResponseReceiver* m_receiver = nullptr;
};
}
