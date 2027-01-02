#pragma once
#include <fcntl.h>
#include <QString>
#include <atomic>

namespace ownership {
inline constexpr int maxPayload = 8 * 1024 * 1024;
inline constexpr int requiredSeals = F_SEAL_WRITE | F_SEAL_GROW | F_SEAL_SHRINK | F_SEAL_SEAL;
inline bool validLeaf(const QString &name) {
    if (name.isEmpty() || name.size() > 128 || name.startsWith('.') || name.startsWith('-'))
        return false;
    for (QChar c : name) {
        const auto n = c.unicode();
        if (!(('a' <= n && n <= 'z') || ('A' <= n && n <= 'Z') ||
              ('0' <= n && n <= '9') || n == '.' || n == '-' || n == '_'))
            return false;
    }
    return true;
}
QString publish(const QString &sender, int fd, uint area, const QString &name,
                const std::atomic_bool &stop);
}
