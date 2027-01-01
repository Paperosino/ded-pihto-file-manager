#include "filename_clipboard_stream.h"
#include <algorithm>
#include <array>
#include <cerrno>
#include <cstdint>
#include <fcntl.h>
#include <poll.h>
#include <sys/eventfd.h>
#include <unistd.h>

namespace hics {
FilenameClipboardStream::FilenameClipboardStream(int ownedFd, size_t limit)
    : m_fd(ownedFd), m_limit(std::min<size_t>(limit, 32 * 1024 * 1024)), m_wakeup(::eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK)) {}
FilenameClipboardStream::~FilenameClipboardStream() {
    if (m_fd >= 0) ::close(m_fd);
    if (m_wakeup >= 0) ::close(m_wakeup);
}
void FilenameClipboardStream::cancel() {
    m_cancelled.store(true);
    const uint64_t value = 1;
    if (m_wakeup >= 0) {
        while (::write(m_wakeup, &value, sizeof(value)) < 0 && errno == EINTR) {}
    }
}
FilenameClipboardStream::Result FilenameClipboardStream::read(std::chrono::steady_clock::time_point deadline) {
    Result out;
    auto fail = [&](const char* code) { out.error = code;return out; };
    if (m_fd < 0 || m_wakeup < 0) return fail("clipboard-channel");
    int flags;
    do { flags = ::fcntl(m_fd, F_GETFL); } while (flags < 0 && errno == EINTR);
    if (flags < 0) return fail("clipboard-channel");
    int configured;
    do { configured = ::fcntl(m_fd, F_SETFL, flags | O_NONBLOCK); } while (configured < 0 && errno == EINTR);
    if (configured < 0) return fail("clipboard-channel");
    std::array<pollfd, 2> fds{{{m_fd, POLLIN, 0}, {m_wakeup, POLLIN, 0}}};
    for (;;) {
        if (m_cancelled.load()) return fail("clipboard-cancelled");
        const auto remaining = std::chrono::duration_cast<std::chrono::milliseconds>(deadline - std::chrono::steady_clock::now()).count();
        if (remaining <= 0) return fail("clipboard-timeout");
        const auto ready = ::poll(fds.data(), fds.size(), static_cast<int>(std::min<int64_t>(remaining, 5000)));
        if (ready < 0) {
            if (errno == EINTR) continue;
            return fail("clipboard-read");
        }
        if (m_cancelled.load()) return fail("clipboard-cancelled");
        if (fds[0].revents & (POLLNVAL | POLLERR)) return fail("clipboard-read");
        if (!(fds[0].revents & (POLLIN | POLLHUP))) continue;
        std::array<char, 4096> bytes;
        const auto count = ::read(m_fd, bytes.data(), std::min(bytes.size(), m_limit + 1 - out.prefix.size()));
        if (count < 0) {
            if (errno == EINTR || errno == EAGAIN) continue;
            return fail("clipboard-read");
        }
        if (!count) return out;
        out.prefix.append(bytes.data(), static_cast<size_t>(count));
        if (out.prefix.size() > m_limit) {
            out.prefix.resize(m_limit);
            out.truncated = true;
            return out;
        }
    }
}
}
