#include "filename_clipboard_stream.h"
#include <array>
#include <cassert>
#include <chrono>
#include <csignal>
#include <future>
#include <thread>
#include <unistd.h>

using hics::FilenameClipboardStream;
using namespace std::chrono_literals;
static std::array<int, 2> channel() {
    std::array<int, 2> fds;
    assert(::pipe(fds.data()) == 0);
    return fds;
}
static auto deadline() { return std::chrono::steady_clock::now() + 2s; }
int main() {
    std::signal(SIGPIPE, SIG_IGN);
    {
        auto fds = channel();
        FilenameClipboardStream stream(fds[0]);
        const std::string text = "\\xFF\r\n";
        assert(::write(fds[1], text.data(), text.size()) == static_cast<ssize_t>(text.size()));
        ::close(fds[1]);
        const auto result = stream.read(deadline());
        assert(result.error.empty() && result.prefix == text && !result.truncated);
    }
    {
        auto fds = channel();
        auto stream = std::make_shared<FilenameClipboardStream>(fds[0]);
        auto reader = std::async(std::launch::async, [stream] { return stream->read(deadline()); });
        const std::string data(FilenameClipboardStream::prefixLimit + 1, 'x');
        size_t written = 0;
        while (written < data.size()) {
            const auto count = ::write(fds[1], data.data() + written, data.size() - written);
            assert(count > 0);
            written += static_cast<size_t>(count);
        }
        ::close(fds[1]);
        const auto result = reader.get();
        assert(result.error.empty() && result.prefix == data.substr(0, FilenameClipboardStream::prefixLimit) && result.truncated);
    }
    {
        auto fds = channel();
        FilenameClipboardStream stream(fds[0]);
        auto reader = std::async(std::launch::async, [&] { return stream.read(deadline()); });
        // Keep the producer open. Cancellation must wake poll, not wait for EOF.
        stream.cancel();
        assert(reader.wait_for(250ms) == std::future_status::ready);
        assert(reader.get().error == "clipboard-cancelled");
        ::close(fds[1]);
    }
    {
        auto fds = channel();
        FilenameClipboardStream stream(fds[0]);
        const auto result = stream.read(std::chrono::steady_clock::now() + 20ms);
        assert(result.error == "clipboard-timeout");
        ::close(fds[1]);
    }
    {
        auto fds = channel();
        FilenameClipboardStream stream(fds[0]);
        auto reader = std::async(std::launch::async, [&] { return stream.read(deadline()); });
        assert(reader.wait_for(10ms) == std::future_status::timeout);
        assert(::write(fds[1], "late", 4) == 4);
        ::close(fds[1]);
        const auto result = reader.get();
        assert(result.error.empty() && result.prefix == "late");
    }
    {
        FilenameClipboardStream stream(-1);
        assert(stream.read(deadline()).error == "clipboard-channel");
    }
}
