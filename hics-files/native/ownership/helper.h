#pragma once
#include "auth.h"
#include "admin.h"
#include "protocol.h"
#include "walk.h"
#include <QCoreApplication>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QDBusUnixFileDescriptor>
#include <QDBusVirtualObject>
#include <QFutureWatcher>
#include <QtConcurrentRun>
#include <atomic>
#include <chrono>
#include <unistd.h>

namespace ownership {
class Helper final : public QDBusVirtualObject {
    QString owner;
    std::atomic_bool stop{false};
    QFutureWatcher<QVariantList> pending;

    static QVariantList reply(QString status, Result r = {}) {
        return {status, r.changed, r.failed, r.skipped, r.visited};
    }

    QVariantList execute(QString sender, QDBusUnixFileDescriptor fd, uint uid, uint gid, bool recursive) {
        auto bus = QDBusConnection::systemBus();
        if (!bus.interface()) return reply("denied");
        const auto caller = bus.interface()->serviceUid(sender);
        if (!caller.isValid() || !eligible(fd.fileDescriptor(), caller.value()) ||
            !authorize(sender, uid, gid, stop, recursive))
            return reply(stop ? "cancelled" : "denied");
        using Clock = std::chrono::steady_clock;
        auto next = Clock::now();
        const auto deadline = next + std::chrono::minutes(5);
        auto cancelled = [&] {
            auto now = Clock::now();
            if (stop || now >= deadline) return true;
            if (now >= next) {
                if (!active(sender)) return true;
                next = now + std::chrono::milliseconds(500);
            }
            return stop.load();
        };
        auto r = walk(fd.fileDescriptor(), caller.value(), uid, gid, recursive, cancelled);
        return reply(r.cancelled ? "cancelled" : r.limited ? "limit" :
                     r.failed ? (r.changed ? "partial" : "failed") : "success", r);
    }

public:
    ~Helper() override { stop = true; pending.waitForFinished(); }
    QString introspect(const QString &) const override {
        return QStringLiteral(R"(<interface name="org.hics.Files.Helper1">
<method name="Chown"><arg type="h" direction="in"/><arg type="u" direction="in"/>
<arg type="u" direction="in"/><arg type="b" direction="in"/>
<arg type="s" direction="out"/><arg type="u" direction="out"/><arg type="u" direction="out"/>
<arg type="u" direction="out"/><arg type="u" direction="out"/></method>
<method name="Publish"><arg type="h" direction="in"/><arg type="u" direction="in"/>
<arg type="s" direction="in"/><arg type="s" direction="out"/><arg type="u" direction="out"/>
<arg type="u" direction="out"/><arg type="u" direction="out"/><arg type="u" direction="out"/></method>
<method name="Cancel"/></interface>)");
    }
    bool handleMessage(const QDBusMessage &m, const QDBusConnection &bus) override {
        if (m.type() != QDBusMessage::MethodCallMessage || m.path() != path ||
            m.interface() != interface || !m.service().startsWith(':')) return false;
        if (m.member() == "Cancel" && m.signature().isEmpty()) {
            if (owner == m.service()) stop = true;
            bus.send(m.createReply());
            return true;
        }
        const bool publishing = m.member() == "Publish" && m.signature() == "hus";
        const bool changing = m.member() == "Chown" && m.signature() == "huub";
        if ((!publishing && !changing) || !m.isReplyRequired()) {
            bus.send(m.createErrorReply(QDBusError::UnknownMethod, "Unsupported operation or signature"));
            return true;
        }
        const auto args = m.arguments();
        const auto fd = args.at(0).value<QDBusUnixFileDescriptor>();
        if (!owner.isEmpty() || !fd.isValid()) {
            bus.send(m.createReply(reply("denied")));
            return true;
        }
        owner = m.service();
        stop = false;
        auto *watcher = new QDBusServiceWatcher(owner, bus, QDBusServiceWatcher::WatchForUnregistration, this);
        connect(watcher, &QDBusServiceWatcher::serviceUnregistered, this, [this](const QString &sender) {
            if (owner == sender) stop = true;
        });
        m.setDelayedReply(true);
        connect(&pending, &QFutureWatcher<QVariantList>::finished, this, [this, bus, m, watcher] {
            watcher->deleteLater();
            owner.clear();
            bus.send(m.createReply(pending.result()));
        }, Qt::SingleShotConnection);
        pending.setFuture(QtConcurrent::run([this, sender = owner, fd, args, publishing] {
            if (publishing)
                return reply(publish(sender, fd.fileDescriptor(), args.at(1).toUInt(),
                                     args.at(2).toString(), stop));
            return execute(sender, fd, args.at(1).toUInt(), args.at(2).toUInt(), args.at(3).toBool());
        }));
        return true;
    }
};
}
