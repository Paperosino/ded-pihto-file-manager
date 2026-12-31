#include "reply.h"
#include <QQmlEngine>
#include <QQuickWindow>
#include <QUuid>

MotionReply::MotionReply(QObject *parent) : QObject(parent) {
    timer_.setSingleShot(true);
    timer_.setTimerType(Qt::PreciseTimer);
    connect(&timer_, &QTimer::timeout, this, [this] {
        const auto ticket = ticket_;
        if (valid(ticket))
            emit due(ticket);
    });
}

void MotionReply::cancel() {
    timer_.stop();
    ticket_.clear();
    for (const auto &connection : std::as_const(subscriptions_))
        disconnect(connection);
    subscriptions_.clear();
    recipient_.clear();
    window_.clear();
}

QString MotionReply::begin(QQuickItem *recipient) {
    cancel();
    if (!recipient || !recipient->window() || !recipient->isVisible()
        || !recipient->window()->isVisible() || qmlEngine(recipient) != qmlEngine(this))
        return {};
    recipient_ = recipient;
    window_ = recipient->window();
    ticket_ = QUuid::createUuid().toString(QUuid::WithoutBraces);
    const auto invalidate = [this, ticket = ticket_] {
        if (ticket != ticket_) return;
        cancel();
        emit invalidated(ticket);
    };
    subscriptions_ = {
        connect(recipient, &QObject::destroyed, this, invalidate),
        connect(recipient, &QQuickItem::windowChanged, this, invalidate),
        connect(recipient, &QQuickItem::visibleChanged, this, invalidate),
        connect(window_, &QObject::destroyed, this, invalidate),
        connect(window_, &QWindow::visibleChanged, this, invalidate)
    };
    return ticket_;
}

bool MotionReply::valid(const QString &ticket) const {
    return !ticket.isEmpty() && ticket == ticket_ && recipient_ && window_
        && recipient_->window() == window_ && recipient_->isVisible() && window_->isVisible();
}

bool MotionReply::accept(const QString &ticket) {
    if (!valid(ticket))
        return false;
    cancel();
    return true;
}

bool MotionReply::defer(const QString &ticket, int delayMs) {
    if (!valid(ticket) || delayMs < 0)
        return false;
    timer_.start(delayMs);
    return true;
}

MotionImageReply::MotionImageReply(QObject *parent) : MotionReply(parent) {
    connect(this, &MotionImageReply::baseChanged, this, [this] {
        if (preview_.isNull())
            emit currentChanged();
    });
}

void MotionImageReply::setBaseImage(const QImage &image) {
    if (!allowed_ || base_.cacheKey() == image.cacheKey())
        return;
    base_ = image;
    emit baseChanged();
}

void MotionImageReply::setAllowed(bool allowed) {
    if (allowed_ == allowed)
        return;
    allowed_ = allowed;
    QPointer<MotionImageReply> guard(this);
    if (!allowed) {
        cancel();
        const bool hadBase = !base_.isNull();
        const bool hadPreview = !preview_.isNull();
        base_ = {};
        preview_ = {};
        if (hadBase)
            emit baseChanged(); // also notifies current after both images are clear
        else if (hadPreview)
            emit currentChanged();
    }
    if (guard)
        emit allowedChanged();
}

QString MotionImageReply::start(QQuickItem *recipient, const QImage &thumbnail) {
    const auto ticket = !allowed_ || thumbnail.isNull() ? QString{} : begin(recipient);
    if (ticket.isEmpty()) {
        discard();
        return {};
    }
    preview_ = thumbnail;
    emit currentChanged();
    return ticket;
}

bool MotionImageReply::upgrade(const QString &ticket, const QImage &image) {
    if (!allowed_ || image.isNull() || !accept(ticket))
        return false;
    preview_ = image;
    emit currentChanged();
    return true;
}

void MotionImageReply::discard() {
    cancel();
    if (!preview_.isNull()) {
        preview_ = {};
        emit currentChanged();
    }
}
