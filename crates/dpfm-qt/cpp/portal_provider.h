#pragma once
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QDBusVirtualObject>
#include <QTimer>
#include <QAbstractItemModel>
#include <QPointer>
#include <QVariantMap>

namespace hics {
class PortalParent;
// Only explicitly routed methods are exported. In particular finish() is
// local to the picker UI and never callable through the session bus.
class PortalProvider final : public QDBusVirtualObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap request READ request NOTIFY requestChanged)
public:
    explicit PortalProvider(QObject* parent);
    ~PortalProvider() override;
    bool start();
    QVariantMap request() const { return m_request; }
    Q_INVOKABLE void attach(QObject* host, const QString& token);
    Q_INVOKABLE void finish(QString token, QStringList uris, bool cancelled, int selected, const QStringList& answers);
    Q_INVOKABLE QAbstractItemModel* filtered(QAbstractItemModel* source, int selected);
    Q_INVOKABLE QString saveUri(const QString& folder, const QString& name) const;

signals:
    void requestChanged();

private slots:
    void busLost();

private:
    QString introspect(const QString& path) const override;
    bool handleMessage(const QDBusMessage&, const QDBusConnection&) override;
    void complete(uint response, const QVariantMap& results = {});
    void clearRequest();
    struct Pending { QDBusMessage call; QString handle; QVariantMap input; };
    QList<Pending> m_pending;
    void advance();
    void discardPending();
    QDBusConnection m_bus;
    QDBusServiceWatcher m_desktop;
    QTimer m_timeout;
    PortalParent* m_parent = nullptr;
    bool m_running = false;
    bool m_ownerChanged = false;
    QString m_owner;
    QString m_handle;
    QDBusMessage m_call;
    QVariantMap m_request;
    QPointer<QAbstractItemModel> m_filtered;
};
} // namespace hics
