#pragma once
#include <QByteArray>
#include <QString>
#include <atomic>
#include <limits>
#include <optional>
#include <utility>

namespace ownership {
// sender must come from the system bus message, never its body. Worker only.
bool authorizePublish(const QString &, const QString &, const QString &, qsizetype, const std::atomic_bool &);
bool active(const QString &sender);
bool authorize(const QString &sender, quint32 uid, quint32 gid, const std::atomic_bool &cancelled, bool recursive);

namespace detail {
bool challenge(const QString &sender, quint32 uid, quint32 gid, const std::atomic_bool &cancelled, bool recursive);
using Accounts = std::pair<QByteArray, QByteArray>;
inline bool validId(quint32 id)
{
    return id != 0 && id != std::numeric_limits<quint32>::max();
}

// No authorization cache. Both session and accounts can change during the prompt.
template<class Session, class Lookup, class Challenge>
bool check(const QString &sender, quint32 uid, quint32 gid, const std::atomic_bool &cancelled,
           Session session, Lookup lookup, Challenge challenge)
{
    if (cancelled || !sender.startsWith(u':') || sender.size() < 2 ||
        !validId(uid) || !validId(gid) || !session(sender))
        return false;
    const auto before = lookup(uid, gid);
    return before && !cancelled && challenge(sender, uid, gid, cancelled) && !cancelled &&
           before == lookup(uid, gid) && session(sender) && !cancelled;
}
} // namespace detail
} // namespace ownership
