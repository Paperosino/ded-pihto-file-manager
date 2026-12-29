#include "desktop_progress.h"
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <limits>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QGuiApplication>
#include <cmath>

namespace {
const QString service = QStringLiteral("org.freedesktop.Notifications");
const QString path = QStringLiteral("/org/freedesktop/Notifications");
const QString appId = QStringLiteral("org.hics.Files");

void closeProgress(const QString& owner, uint id)
{
    if (!id || !owner.startsWith(':')) return;
    auto msg = QDBusMessage::createMethodCall(owner, path, service, "CloseNotification");
    msg << id;
    QDBusConnection::sessionBus().call(msg, QDBus::NoBlock);
}
}
namespace hics {
DesktopProgress::DesktopProgress(QObject* parent) : QObject(parent)
{
    timer.setSingleShot(true);
    timer.setTimerType(Qt::PreciseTimer);
    connect(&timer, &QTimer::timeout, this, &DesktopProgress::publish);
}

void DesktopProgress::ensureOwnerWatch()
{
    if (watchingOwner) return;
    // A daemon can relinquish its name without disconnecting. Its numeric IDs
    // and action authority must not survive the handoff, even during lookup.
    auto* watcher = new QDBusServiceWatcher(service, QDBusConnection::sessionBus(),
        QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
        [this](const QString&, const QString& previous, const QString&) {
            if (previous.isEmpty()) return;
            invalidateCompletion();
            ++generation;
            closeProgress(owner, id);
            owner.clear();
            id = 0;
            // Keep the dock and cadence alive. The next tick resolves the new owner.
        });
    watchingOwner = true;
}

DesktopProgress::~DesktopProgress() { finish(); invalidateCompletion(); }

void DesktopProgress::retireCompletion()
{
    if (!completionOwner.isEmpty()) {
        auto bus = QDBusConnection::sessionBus();
        bus.disconnect(completionOwner, path, service, "ActionInvoked", this, SLOT(invoked(uint,QString)));
        bus.disconnect(completionOwner, path, service, "NotificationClosed", this, SLOT(closed(uint,uint)));
    }
    completionOwner.clear();
    completionId = 0;
    undoAvailable = openAvailable = false;
    ++completionEpoch;
}

void DesktopProgress::invalidateCompletion()
{
    closeProgress(completionOwner, completionId);
    retireCompletion();
}

void DesktopProgress::closed(uint number, uint)
{
    if (number && number == completionId) retireCompletion();
}

void DesktopProgress::invoked(uint number, const QString& key)
{
    if (!number || number != completionId ||
        !((key == "open" && openAvailable) || (key == "undo" && undoAvailable))) return;
    invalidateCompletion();
    Q_EMIT completionAction(key == "undo");
}

void DesktopProgress::complete(const QString& title, const QString& body, const QString& open,
                               const QString& undo, bool canUndo)
{
    finish();
    invalidateCompletion();
    auto bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) return;
    ensureOwnerWatch();
    auto lookup = QDBusMessage::createMethodCall("org.freedesktop.DBus", "/org/freedesktop/DBus",
                                                 "org.freedesktop.DBus", "GetNameOwner");
    lookup << service;
    auto* watcher = new QDBusPendingCallWatcher(bus.asyncCall(lookup, 1500), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, epoch=completionEpoch, title, body, open, undo, canUndo](auto* reply) {
        reply->deleteLater();
        QDBusPendingReply<QString> result = *reply;
        if (epoch != completionEpoch || result.isError() || !result.value().startsWith(':')) return;
        const auto recipient = result.value();
        auto channel = QDBusConnection::sessionBus();
        completionOwner = recipient;
        if (!channel.connect(recipient,path,service,"ActionInvoked",this,SLOT(invoked(uint,QString))) ||
            !channel.connect(recipient,path,service,"NotificationClosed",this,SLOT(closed(uint,uint)))) {
            retireCompletion();
            return;
        }
        QStringList actions;
        if (canUndo) actions << "undo" << undo;
        if (!open.isEmpty()) actions << "open" << open;
        auto msg = QDBusMessage::createMethodCall(recipient,path,service,"Notify");
        msg.setAutoStartService(false);
        msg << title << uint(0) << QStringLiteral("folder-copy") << body << QString()
            << actions << QVariantMap{{"desktop-entry",appId}} << 10000;
        auto* pendingReply = new QDBusPendingCallWatcher(channel.asyncCall(msg,1500),this);
        connect(pendingReply,&QDBusPendingCallWatcher::finished,this,[this,epoch,recipient,canUndo,canOpen=!open.isEmpty()](auto* notification) {
            notification->deleteLater();
            QDBusPendingReply<uint> answer = *notification;
            if (epoch != completionEpoch) {
                if (!answer.isError()) closeProgress(recipient,answer.value());
                return;
            }
            if (answer.isError() || !answer.value()) { retireCompletion(); return; }
            completionId = answer.value();
            undoAvailable = canUndo;
            openAvailable = canOpen;
        });
    });
}

void DesktopProgress::update(bool active, double fraction, const QString& title, const QString& label)
{
    if (!active) {
        finish();
        return;
    }
    percent = std::isfinite(fraction) ? qBound(0, int(qBound(0.0, fraction, 1.0)*100), 99) : 0;
    titleText = title;
    labelText = label;
    if (!running) {
        running = true;
        timer.start(2000);
    }
}

void DesktopProgress::launcher(bool visible)
{
    auto msg = QDBusMessage::createSignal("/org/hics/Files/LauncherEntry",
                                         "com.canonical.Unity.LauncherEntry", "Update");
    const auto desktop = QGuiApplication::desktopFileName();
    const auto name = desktop.isEmpty() ? appId : desktop;
    msg << ("application://" + name + (name.endsWith(".desktop") ? "" : ".desktop"))
        << QVariantMap{{"progress-visible", visible}, {"progress", visible ? percent / 100.0 : 0.0}};
    QDBusConnection::sessionBus().send(msg);
}

void DesktopProgress::publish()
{
    if (!running) return;
    shown = true;
    launcher(true);
    // Allow time for dispatch jitter. Never queue one D-Bus call per file.
    timer.start(550);
    if (pending) return;
    if (owner.isEmpty()) {
        ensureOwnerWatch();
        auto lookup = QDBusMessage::createMethodCall("org.freedesktop.DBus", "/org/freedesktop/DBus",
                                                     "org.freedesktop.DBus", "GetNameOwner");
        lookup << service;
        pending = true;
        auto* watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(lookup, 1500), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, epoch=generation](auto* reply) {
            pending = false;
            reply->deleteLater();
            QDBusPendingReply<QString> result = *reply;
            if (epoch != generation || !running || result.isError() || !result.value().startsWith(':')) return;
            owner = result.value();
            notify();
        });
        return;
    }
    notify();
}

void DesktopProgress::notify()
{
    timer.start(550);
    auto msg = QDBusMessage::createMethodCall(owner, path, service, "Notify");
    msg.setAutoStartService(false);
    msg << titleText << id << QStringLiteral("folder-copy") << labelText
        << (QString::number(percent) + "%") << QStringList{}
        << QVariantMap{{"progress", percent}, {"value", percent}, {"resident", true},
                       {"desktop-entry", appId}, {"suppress-sound", true}}
        << 4000;
    pending = true;
    auto* watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 1500), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, epoch=generation, recipient=owner, replaced=id](auto* reply) {
        pending = false;
        reply->deleteLater();
        QDBusPendingReply<uint> result = *reply;
        if (epoch != generation || !running) {
            // finish() or owner handoff already retired the original ID.
            // A late reply only needs cleanup if it created a new notification.
            if (!result.isError() && result.value() != replaced)
                closeProgress(recipient, result.value());
            return;
        }
        if (result.isError() || !result.value()) {
            owner.clear();
            id = 0;
            return;
        }
        id = result.value();
    });
}

void DesktopProgress::finish()
{
    if (!running) return;
    ++generation;
    timer.stop();
    running = false;
    if (shown) launcher(false);
    shown = false;
    closeProgress(owner, id);
    owner.clear();
    id = 0;
}
}

namespace hics {
SleepMonitor::SleepMonitor(QObject* parent) : QObject(parent)
{
    auto bus = QDBusConnection::systemBus();
    if (bus.isConnected() &&
        !bus.connect(QStringLiteral("org.freedesktop.login1"),
                     QStringLiteral("/org/freedesktop/login1"),
                     QStringLiteral("org.freedesktop.login1.Manager"),
                     QStringLiteral("PrepareForSleep"), QStringLiteral("b"),
                     this, SLOT(prepareForSleep(bool))))
        qWarning("Could not subscribe to login1 sleep events");
    if (!bus.isConnected()) return;
    deadline.setSingleShot(true);
    connect(&deadline, &QTimer::timeout, this, [this] {
        qWarning("Sleep preparation exceeded the local delay budget");
        checkpointReady(cycle);
    });
    auto* watcher = new QDBusServiceWatcher(QStringLiteral("org.freedesktop.login1"), bus,
        QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
        [this](const QString&, const QString&, const QString& owner) {
            ++request;
            inhibitor = {};
            if (asleep) prepareForSleep(false);
            else if (!owner.isEmpty()) armDelay();
        });
    armDelay();
}

void SleepMonitor::armDelay()
{
    // logind must see the delay lock BEFORE PrepareForSleep(true).
    auto msg = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.login1"),
        QStringLiteral("/org/freedesktop/login1"), QStringLiteral("org.freedesktop.login1.Manager"),
        QStringLiteral("Inhibit"));
    msg.setAutoStartService(false);
    msg << QStringLiteral("sleep") << QStringLiteral("org.hics.Files")
        << QStringLiteral("Checkpoint file operations") << QStringLiteral("delay");
    auto* pending = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(msg, 1500), this);
    connect(pending, &QDBusPendingCallWatcher::finished, this,
        [this, epoch=++request](auto* watcher) {
            QDBusPendingReply<QDBusUnixFileDescriptor> reply = *watcher;
            watcher->deleteLater();
            if (asleep || epoch != request) return;
            if (reply.isError() || !reply.value().isValid()) {
                qWarning("Sleep delay unavailable, continuing with best-effort checkpoint");
                return;
            }
            inhibitor = reply.value();
        });
}

void SleepMonitor::checkpointReady(int expected)
{
    if (!asleep || expected != cycle) return;
    deadline.stop();
    inhibitor = {};
}

void SleepMonitor::prepareForSleep(bool sleeping)
{
    if (sleeping == asleep) return;
    asleep = sleeping;
    ++request;
    if (sleeping) {
        cycle = cycle == std::numeric_limits<int>::max() ? 1 : cycle + 1;
        deadline.start(3800);
        Q_EMIT suspending(cycle);
    } else {
        deadline.stop();
        inhibitor = {};
        armDelay();
        Q_EMIT resumed();
    }
}
}
