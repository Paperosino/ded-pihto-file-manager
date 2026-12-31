#pragma once
#include <QPointer>
#include <QQuickItem>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

// One outstanding application-owned asynchronous result per visual recipient.
class MotionReply : public QObject {
    Q_OBJECT
    QML_ELEMENT
public:
    explicit MotionReply(QObject *parent = nullptr);
    Q_INVOKABLE QString begin(QQuickItem *recipient);
    Q_INVOKABLE bool accept(const QString &ticket);
    Q_INVOKABLE void cancel();
    Q_INVOKABLE bool defer(const QString &ticket, int delayMs);

signals:
    void due(const QString &ticket);

private:
    bool valid(const QString &ticket) const;
    QPointer<QQuickItem> recipient_;
    QPointer<QQuickWindow> window_;
    QList<QMetaObject::Connection> subscriptions_;
    QTimer timer_;
    QString ticket_;
};
