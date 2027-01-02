#pragma once
#include <atomic>
#include <chrono>
#include <cstddef>
#include <memory>
#include <string>

namespace hics {
// Plain worker state only: no Qt object, selection device or provider crosses threads.
class FilenameClipboardStream final {
public:
    static constexpr size_t prefixLimit = 16384;
    struct Result {
        std::string prefix;
        bool truncated = false;
        std::string error;
    };
    explicit FilenameClipboardStream(int ownedFd, size_t limit = prefixLimit);
    ~FilenameClipboardStream();
    FilenameClipboardStream(const FilenameClipboardStream&) = delete;
    FilenameClipboardStream& operator=(const FilenameClipboardStream&) = delete;
    void cancel();
    Result read(std::chrono::steady_clock::time_point deadline);
private:
    int m_fd;
    const size_t m_limit;
    int m_wakeup;
    std::atomic_bool m_cancelled{false};
};
}
