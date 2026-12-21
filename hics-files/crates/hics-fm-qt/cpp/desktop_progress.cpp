#include "desktop_progress.h"
#include <QDBusConnection>
#include <QDBusMessage>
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

DesktopProgress::~DesktopProgress() { finish(); }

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
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, epoch=generation, recipient=owner](auto* reply) {
        pending = false;
        reply->deleteLater();
        QDBusPendingReply<uint> result = *reply;
        if (result.isError()) {
            owner.clear();
            id = 0;
            return;
        }
        // IDs belong to one daemon process. Never send an old ID to a new owner.
        if (epoch != generation || !running) {
            closeProgress(recipient, result.value());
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
}

void SleepMonitor::prepareForSleep(bool sleeping)
{
    if (!sleeping)
        Q_EMIT resumed();
}
}
