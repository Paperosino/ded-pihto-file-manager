#pragma once
#include <QObject>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>
#include <QDBusUnixFileDescriptor>
namespace hics {
class OwnershipClient : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantMap accounts READ accounts NOTIFY accountsChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(QString status READ status NOTIFY updated)
    Q_PROPERTY(uint changed READ changed NOTIFY updated)
    Q_PROPERTY(uint skipped READ skipped NOTIFY updated)
    Q_PROPERTY(uint visited READ visited NOTIFY updated)
    Q_PROPERTY(uint failed READ failed NOTIFY updated)
public:
    using QObject::QObject;
    ~OwnershipClient() override;
    QVariantMap accounts() const { return localAccounts; }
    bool busy() const { return !connection.isEmpty(); }
    QString status() const { return outcome; }
    uint changed() const { return successes; }
    uint skipped() const { return omissions; }
    uint visited() const { return total; }
    uint failed() const { return errors; }
    Q_INVOKABLE bool prepare(const QString &uri, const QString &identity);
    Q_INVOKABLE void start(const QString &uri, const QString &uid, const QString &gid, bool recursive);
    Q_INVOKABLE void cancel();
    Q_INVOKABLE void reset();
signals:
    void accountsChanged();
    void busyChanged();
    void updated();
private:
#ifdef HICS_OWNERSHIP_TEST
    friend struct WireFixture;
#endif
    QVariantMap localAccounts;
    bool readingAccounts = false;
    void refreshAccounts();
    bool stopping = false;
    void send(uint uid, uint gid, bool recursive);
    void finish(const QString &result);
    QDBusUnixFileDescriptor target;
    QString selection, outcome, connection, destination;
    uint successes = 0, errors = 0, omissions = 0, total = 0;
};
}
