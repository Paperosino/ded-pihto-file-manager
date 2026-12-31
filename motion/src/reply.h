#pragma once
#include <QImage>
#include <QPointer>
#include <QQuickItem>
#include <chrono>

class MotionDeadlines;
#include <QtQml/qqmlregistration.h>

// One outstanding application-owned asynchronous result per visual recipient.
class MotionReply : public QObject {
    Q_OBJECT
    QML_ELEMENT
public:
    explicit MotionReply(QObject *parent = nullptr);
    ~MotionReply() override;
    Q_INVOKABLE QString begin(QQuickItem *recipient);
    Q_INVOKABLE bool accept(const QString &ticket);
    Q_INVOKABLE void cancel();
    Q_INVOKABLE bool defer(const QString &ticket, int delayMs);

signals:
    void due(const QString &ticket);
    void invalidated(const QString &ticket);

private:
    friend class MotionDeadlines;
    bool valid(const QString &ticket) const;
    QPointer<QQuickItem> recipient_;
    QPointer<QQuickWindow> window_;
    QList<QMetaObject::Connection> subscriptions_;
    QPointer<MotionDeadlines> deadlines_;
    std::chrono::steady_clock::time_point deadline_;
    QString ticket_;
};

// A decoded preview is owned independently of the geometry request.
class MotionImageReply : public MotionReply {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QImage baseImage READ baseImage WRITE setBaseImage NOTIFY baseChanged FINAL)
    Q_PROPERTY(QImage current READ current NOTIFY currentChanged FINAL)
public:
    explicit MotionImageReply(QObject *parent = nullptr);
    Q_PROPERTY(bool allowed READ allowed WRITE setAllowed NOTIFY allowedChanged FINAL)
    bool allowed() const { return allowed_; }
    void setAllowed(bool allowed);
    QImage baseImage() const { return base_; }
    void setBaseImage(const QImage &image);
    QImage current() const { return preview_.isNull() ? base_ : preview_; }
    Q_INVOKABLE QString start(QQuickItem *recipient, const QImage &thumbnail);
    Q_INVOKABLE bool upgrade(const QString &ticket, const QImage &image);
    Q_INVOKABLE void discard();

signals:
    void allowedChanged();
    void baseChanged();
    void currentChanged();

private:
    bool allowed_ = true;
    QImage base_, preview_;
};
