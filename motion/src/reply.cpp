#include "reply.h"
#include <QQmlEngine>
#include <QQuickWindow>
#include <QUuid>

#include <QTimer>
#include <map>
#include <algorithm>

// One wakeup for the first pending delay in this window. No frame polling.
class MotionDeadlines final : public QTimer {
    Q_OBJECT
    using Clock = std::chrono::steady_clock;
    using Key = std::pair<Clock::time_point, QString>;
    std::map<Key, QPointer<MotionReply>> pending_;

    void arm() {
        if (pending_.empty()) {
            stop();
            return;
        }
        const auto remaining = pending_.begin()->first.first - Clock::now();
        start(std::max(std::chrono::milliseconds::zero(),
                       std::chrono::ceil<std::chrono::milliseconds>(remaining)));
    }

    void dispatch() {
        const auto cutoff = Clock::now();
        QPointer<MotionDeadlines> guard(this);
        while (!pending_.empty() && pending_.begin()->first.first <= cutoff) {
            const auto entry = pending_.extract(pending_.begin());
            auto reply = entry.mapped();
            if (!reply)
                continue;
            reply->deadlines_.clear();
            const auto &ticket = entry.key().second;
            if (reply->valid(ticket))
                emit reply->due(ticket);
            if (!guard)
                return;
        }
        arm();
    }

public:
    explicit MotionDeadlines(QQuickWindow *window) : QTimer(window) {
        setObjectName(QStringLiteral("motionReplyDeadlines"));
        setSingleShot(true);
        setTimerType(Qt::PreciseTimer);
        connect(this, &QTimer::timeout, this, &MotionDeadlines::dispatch);
    }

    void remove(MotionReply *reply) {
        auto it = pending_.find({reply->deadline_, reply->ticket_});
        if (it == pending_.end())
            return;
        const bool first = it == pending_.begin();
        pending_.erase(it);
        reply->deadlines_.clear();
        if (first)
            arm();
    }

    void schedule(MotionReply *reply, int delayMs) {
        if (reply->deadlines_)
            remove(reply);
        reply->deadline_ = Clock::now() + std::chrono::milliseconds(delayMs);
        reply->deadlines_ = this;
        const auto result = pending_.emplace(Key{reply->deadline_, reply->ticket_}, reply);
        if (result.first == pending_.begin())
            arm();
    }
};

MotionReply::MotionReply(QObject *parent) : QObject(parent) {}

MotionReply::~MotionReply() {
    cancel();
}

void MotionReply::cancel() {
    if (deadlines_)
        deadlines_->remove(this);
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
    auto *queue = window_->findChild<MotionDeadlines *>(Qt::FindDirectChildrenOnly);
    if (!queue)
        queue = new MotionDeadlines(window_);
    queue->schedule(this, delayMs);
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

#include "reply.moc"
