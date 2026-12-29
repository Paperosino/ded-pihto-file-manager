// Loaded only in the isolated full-image helper for the first BMP. Warm-up
// readers use QBuffer. Keep Qt's real image decoder and the worker sandbox.
#include <QFile>
#include <QImageReader>
#include <poll.h>
#include <unistd.h>

QImage QImageReader::read() {
    auto *input = qobject_cast<QFile *>(device());
    if (input && input->handle() == STDIN_FILENO && format() == "bmp") {
        if (::write(STDERR_FILENO, "UX_HELD\n", 8) != 8)
            _exit(91);
        if (::poll(nullptr, 0, 1250) != 0)
            _exit(92);
        if (::write(STDERR_FILENO, "UX_RELEASE\n", 11) != 11)
            _exit(93);
    }
    QImage decoded;
    if (!read(&decoded))
        return {};
    return decoded;
}
