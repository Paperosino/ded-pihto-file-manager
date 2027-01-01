// A standalone, resource-limited preview decoder. No user pathname crosses this boundary:
// descriptor 0 is a parent-opened regular file and descriptor 1 is the bounded result.
#include <gio/gio.h>
#include <QCoreApplication>
#include <QFile>
#include <QImage>
#include <QImageReader>
#include <QColorSpace>
#include <QBuffer>
#include <QStringDecoder>
#include <QImageWriter>
#include <QJsonDocument>
#include <QJsonObject>
#include <QDir>
#include <seccomp.h>
#include <linux/landlock.h>
#include <sys/syscall.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <fcntl.h>
#include <cerrno>
#include <sys/resource.h>
#include <linux/ioprio.h>
#include <sys/stat.h>
#include <unistd.h>
#include <algorithm>
#include <cstring>

namespace {
constexpr qint64 maxText = 64 * 1024;
constexpr qint64 maxImageInput = 256 * 1024 * 1024;
constexpr qint64 maxSvgInput = 256 * 1024;
constexpr qint64 maxOutput = 32 * 1024 * 1024;
constexpr qint64 maxPixels = 128 * 1000 * 1000;
constexpr int maxLines = 40;
constexpr int maxSvgNodes = 100000;
void limit(decltype(RLIMIT_AS) resource, rlim_t amount) {
    const rlimit value{amount, amount};
    if (::setrlimit(resource, &value) != 0) ::_exit(120);
}
int error(const char* code) {
    const QByteArray result = QByteArray("E:") + code + '\n';
    if (::write(STDOUT_FILENO, result.constData(), size_t(result.size())) < 0) return 121;
    return 1;
}
bool writeAll(const QByteArray& bytes) {
    qsizetype done = 0;
    while (done < bytes.size()) {
        const auto written = ::write(STDOUT_FILENO, bytes.constData() + done, size_t(bytes.size() - done));
        if (written <= 0) return false;
        done += written;
    }
    return true;
}
bool landlock() {
    const long abi = ::syscall(SYS_landlock_create_ruleset, nullptr, 0, LANDLOCK_CREATE_RULESET_VERSION);
    if (abi < 6) return false;
    landlock_ruleset_attr attr{};
    attr.handled_access_fs = LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_WRITE_FILE
        | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR | LANDLOCK_ACCESS_FS_REMOVE_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_FILE | LANDLOCK_ACCESS_FS_MAKE_CHAR | LANDLOCK_ACCESS_FS_MAKE_DIR
        | LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_MAKE_SOCK | LANDLOCK_ACCESS_FS_MAKE_FIFO
        | LANDLOCK_ACCESS_FS_MAKE_BLOCK | LANDLOCK_ACCESS_FS_MAKE_SYM;
    if (abi >= 2) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_REFER;
    if (abi >= 3) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_TRUNCATE;
    if (abi >= 5) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_IOCTL_DEV;
    if (abi >= 9) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_RESOLVE_UNIX;
    const int rules = int(::syscall(SYS_landlock_create_ruleset, &attr, sizeof(attr), 0));
    if (rules < 0) return false;
    // No path-beneath grants: all required libraries/plugins have already been loaded;
    // the sole input is an inherited file descriptor, which Landlock leaves usable.
    const bool ok = ::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
        && ::syscall(SYS_landlock_restrict_self, rules, 0) == 0;
    ::close(rules);
    return ok;
}
bool seccomp() {
    auto* ctx = seccomp_init(SCMP_ACT_ERRNO(EPERM));
    if (!ctx) return false;
    const int allowed[] = { SCMP_SYS(read), SCMP_SYS(write), SCMP_SYS(close), SCMP_SYS(readv),
        SCMP_SYS(writev), SCMP_SYS(pread64), SCMP_SYS(pwrite64), SCMP_SYS(lseek), SCMP_SYS(fstat),
        SCMP_SYS(newfstatat), SCMP_SYS(fstatfs), SCMP_SYS(mmap), SCMP_SYS(mprotect), SCMP_SYS(munmap),
        SCMP_SYS(mremap), SCMP_SYS(brk), SCMP_SYS(madvise), SCMP_SYS(futex), SCMP_SYS(set_robust_list),
        SCMP_SYS(rseq), SCMP_SYS(rt_sigaction), SCMP_SYS(rt_sigprocmask), SCMP_SYS(rt_sigreturn),
        SCMP_SYS(sigaltstack), SCMP_SYS(exit), SCMP_SYS(exit_group), SCMP_SYS(getpid), SCMP_SYS(gettid),
        SCMP_SYS(getrandom), SCMP_SYS(clock_gettime), SCMP_SYS(getuid), SCMP_SYS(geteuid),
        SCMP_SYS(getgid), SCMP_SYS(getegid), SCMP_SYS(wait4), SCMP_SYS(poll), SCMP_SYS(ppoll), SCMP_SYS(sched_yield) };
    for (const auto syscall : allowed) {
        if (seccomp_rule_add(ctx, SCMP_ACT_ALLOW, syscall, 0) != 0) { seccomp_release(ctx); return false; }
    }
    // Qt6.12 classifies an inherited QFile with statx(fd0, "", AT_EMPTY_PATH).
    // Metadata of the supplied descriptor is allowed; no open syscall is introduced.
    if (seccomp_rule_add(ctx, SCMP_ACT_ALLOW, SCMP_SYS(statx), 1,
            SCMP_A0_32(SCMP_CMP_EQ, STDIN_FILENO)) != 0) { seccomp_release(ctx); return false; }
    // No clone/clone3: these raster/text paths need no decoder threads. In particular no
    // process can be forked, and no file/network/exec syscall is present in the allowlist.
    if (seccomp_attr_set(ctx, SCMP_FLTATR_CTL_TSYNC, 1) != 0) { seccomp_release(ctx); return false; }
    for (const int flag : {F_GETFL, F_GETFD, F_SETFD}) {
        if (seccomp_rule_add(ctx, SCMP_ACT_ALLOW, SCMP_SYS(fcntl), 1, SCMP_A1_32(SCMP_CMP_EQ, flag)) != 0) { seccomp_release(ctx); return false; }
    }
    const bool ok = seccomp_load(ctx) == 0;
    seccomp_release(ctx);
    return ok;
}
void warmPlugins() {
    // Explicitly instantiate every allowed handler while all data is trusted. Plugin
    // dlopen and codec library loading must finish BEFORE open* becomes forbidden.
    static const auto pixel = QByteArray::fromBase64("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==");
    (void)QCoreApplication::applicationDirPath();
    for (const auto& format : {QByteArray("png"), QByteArray("jpeg"), QByteArray("webp"), QByteArray("gif"), QByteArray("bmp"), QByteArray("avif")}) {
        QBuffer buffer;
        buffer.setData(pixel);
        buffer.open(QIODevice::ReadOnly);
        QImageReader reader(&buffer, format);
        reader.setAutoDetectImageFormat(false);
        (void)reader.size();
        (void)reader.read();
    }
    // The Qt SVG image plugin is loaded before Landlock/seccomp. Only the already
    // validated, link-free SVG subset ever reaches it afterwards.
    const QByteArray svg = QByteArrayLiteral(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\">"
        "<rect width=\"1\" height=\"1\"/></svg>");
    QBuffer svgBuffer;
    svgBuffer.setData(svg);
    svgBuffer.open(QIODevice::ReadOnly);
    QImageReader svgReader(&svgBuffer, "svg");
    svgReader.setAutoDetectImageFormat(false);
    (void)svgReader.size();
    (void)svgReader.read();
    QImage image(1, 1, QImage::Format_RGBA8888);
    image.fill(Qt::transparent);
    QByteArray bytes;
    QBuffer output(&bytes);
    output.open(QIODevice::WriteOnly);
    image.save(&output, "PNG");
}
void closeAmbientDescriptors() {
#ifdef SYS_close_range
    if (::syscall(SYS_close_range, 3U, ~0U, 0) == 0) return;
#endif
    // Older kernels: enumerate this process's descriptors, not an arbitrary numeric cap.
    // QDir has finished and closed its own directory fd before any close below occurs.
    const auto descriptors = QDir("/proc/self/fd").entryList(QDir::AllEntries | QDir::NoDotAndDotDot);
    for (const auto& name : descriptors) {
        bool ok = false;
        const int fd = name.toInt(&ok);
        if (ok && fd >= 3) ::close(fd);
    }
}
int isolationTest(bool landlocked, bool filtered, bool landlockFileDenied) {
    errno = 0; const int fd = ::open("/etc/passwd", O_RDONLY | O_CLOEXEC);
    const int fileError = errno; if (fd >= 0) ::close(fd);
    errno = 0; const int socket = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    const int socketError = errno; if (socket >= 0) ::close(socket);
    errno = 0; const auto child = filtered ? ::fork() : -1;
    const int forkError = errno;
    if (child == 0) ::_exit(119);
    if (child > 0) { int status = 0; (void)::waitpid(child, &status, 0); }
    const QJsonObject report{{"landlock", landlocked}, {"seccomp", filtered}, {"landlockFileDenied", landlockFileDenied},
        {"fileDenied", fd < 0 && (fileError == EACCES || fileError == EPERM)},
        {"networkDenied", socket < 0 && socketError == EPERM},
        {"forkDenied", child < 0 && forkError == EPERM}};
    return writeAll(QByteArray("D") + QJsonDocument(report).toJson(QJsonDocument::Compact)) ? 0 : 121;
}
bool raster(const QByteArray& format) {
    return format == "png" || format == "jpeg" || format == "jpg" || format == "webp"
        || format == "gif" || format == "bmp" || format == "avif";
}
// Shared by the plain-text preview and the bounded text thumbnail. Mapping is bounded
// even for multi-gigabyte text. A concurrent truncate can terminate this helper
// (SIGBUS), never the UI process; the parent treats that as a failed preview.
bool decodeText(QFile& input, qint64 size, QString& decoded, bool& truncated, const char*& code) {
    code = nullptr;
    decoded.clear();
    truncated = false;
    const auto count = std::min(size, maxText);
    if (count == 0) return true;
    auto* mapped = input.map(0, count);
    if (!mapped) { code = "read_failed"; return false; }
    QByteArray bytes(reinterpret_cast<const char*>(mapped), qsizetype(count));
    input.unmap(mapped);
    truncated = size > count;
    int lines = 0;
    for (qsizetype i = 0; i < bytes.size(); ++i) {
        if (bytes[i] == '\0') { code = "unsupported"; return false; }
        if (bytes[i] == '\n' && ++lines == maxLines) {
            truncated = truncated || i + 1 < bytes.size();
            bytes.truncate(i + 1);
            break;
        }
    }
    // A bounded prefix may end in the middle of one UTF-8 codepoint. Trim only a trailing
    // incomplete codepoint; malformed input anywhere else is an explicit unsupported type.
    if (truncated) {
        const auto end = bytes.size();
        qsizetype start = end;
        while (start > 0 && (uchar(bytes[start - 1]) & 0xc0) == 0x80) --start;
        if (start > 0) {
            const auto lead = uchar(bytes[start - 1]);
            const int length = lead >= 0xf0 && lead <= 0xf4 ? 4 : lead >= 0xe0 && lead <= 0xef ? 3 : lead >= 0xc2 && lead <= 0xdf ? 2 : 1;
            if (length > end - (start - 1)) bytes.truncate(start - 1);
        }
    }
    QStringDecoder decoder(QStringDecoder::Utf8);
    decoded = decoder(bytes);
    if (decoder.hasError()) { decoded.clear(); code = "encoding_unsupported"; return false; }
    // Control bytes other than ordinary text whitespace make this a binary object.
    for (auto c : decoded) {
        if (c.unicode() < 0x20 && c != '\n' && c != '\r' && c != '\t') {
            decoded.clear();
            code = "unsupported";
            return false;
        }
    }
    return true;
}
int text(QFile& input, qint64 size) {
    QString decoded;
    bool truncated = false;
    const char* code = nullptr;
    if (!decodeText(input, size, decoded, truncated, code))
        return error(code ? code : "read_failed");
    // Render at most 40 displayed lines and force-wrap very long lines at 200
    // characters, so one minified line cannot become hundreds of rows.
    QString rendered;
    int rendered_lines = 1;
    int column = 0;
    bool cut = false;
    for (auto c : decoded) {
        if (c == '\n') {
            if (rendered_lines >= maxLines) { cut = true; break; }
            rendered += '\n';
            ++rendered_lines;
            column = 0;
        } else {
            if (column >= 200) {
                if (rendered_lines >= maxLines) { cut = true; break; }
                rendered += '\n';
                ++rendered_lines;
                column = 0;
            }
            rendered += c;
            ++column;
        }
    }
    truncated = truncated || cut;
    return writeAll(QByteArray(truncated ? "T1\n" : "T0\n") + rendered.toUtf8()) ? 0 : 121;
}
// Fixed 3x5 bitmap glyphs keep text thumbnails independent of fontconfig/font files,
// so no path access or font parser runs after the sandbox is installed.
void glyphPattern(ushort u, quint8 rows[5]) {
    static const quint8 font[36][5] = {
        {2,5,7,5,5}, {6,5,6,5,6}, {3,4,4,4,3}, {6,5,5,5,6}, {7,4,6,4,7}, {7,4,6,4,4},
        {3,4,5,5,3}, {5,5,7,5,5}, {7,2,2,2,7}, {1,1,1,5,2}, {5,5,6,5,5}, {4,4,4,4,7},
        {5,7,5,5,5}, {6,5,5,5,5}, {2,5,5,5,2}, {6,5,6,4,4}, {2,5,5,6,3}, {6,5,6,5,5},
        {3,4,2,1,6}, {7,2,2,2,2}, {5,5,5,5,7}, {5,5,5,5,2}, {5,5,7,7,5}, {5,5,2,5,5},
        {5,5,2,2,2}, {7,1,2,4,7},
        {7,5,5,5,7}, {2,6,2,2,7}, {6,1,2,4,7}, {6,1,2,1,6}, {5,5,7,1,1}, {7,4,6,1,6},
        {3,4,7,5,7}, {7,1,2,2,2}, {7,5,7,5,7}, {7,5,7,1,6},
    };
    ushort c = u;
    if (c >= 'a' && c <= 'z') c = ushort(c - ('a' - 'A'));
    if (c >= 'A' && c <= 'Z') { std::copy_n(font[c - 'A'], 5, rows); return; }
    if (c >= '0' && c <= '9') { std::copy_n(font[26 + c - '0'], 5, rows); return; }
    const auto set = [&](quint8 a, quint8 b, quint8 d, quint8 e, quint8 f) {
        rows[0] = a; rows[1] = b; rows[2] = d; rows[3] = e; rows[4] = f;
    };
    switch (c) {
        case ' ': set(0,0,0,0,0); return;
        case '.': set(0,0,0,0,2); return;
        case ',': set(0,0,0,2,4); return;
        case '-': set(0,0,7,0,0); return;
        case '_': set(0,0,0,0,7); return;
        case '/': set(1,1,2,4,4); return;
        case '\\': set(4,4,2,1,1); return;
        case ':': set(0,2,0,2,0); return;
        case ';': set(0,2,0,2,4); return;
        case '!': set(2,2,2,0,2); return;
        case '?': set(6,1,2,0,2); return;
        case '(': set(2,4,4,4,2); return;
        case ')': set(2,1,1,1,2); return;
        case '[': set(6,2,2,2,6); return;
        case ']': set(3,1,1,1,3); return;
        case '{': set(2,4,6,4,2); return;
        case '}': set(2,1,3,1,2); return;
        case '=': set(0,7,0,7,0); return;
        case '+': set(0,2,7,2,0); return;
        case '*': set(0,5,2,5,0); return;
        case '#': set(5,7,5,7,5); return;
        case '%': set(5,1,2,4,5); return;
        case '&': set(2,5,2,5,3); return;
        case '$': set(3,6,2,3,6); return;
        case '@': set(3,5,7,4,3); return;
        case '\'': set(2,2,0,0,0); return;
        case '"': set(5,5,0,0,0); return;
        case '<': set(1,2,4,2,1); return;
        case '>': set(4,2,1,2,4); return;
        case '|': set(2,2,2,2,2); return;
        case '^': set(2,5,0,0,0); return;
        case '`': set(4,2,0,0,0); return;
        case '~': set(0,3,5,0,0); return;
        default: set(7,5,5,5,7); return;
    }
}
QImage textThumbnailImage(const QString& text) {
    constexpr int edge = 256, scale = 2, margin = 8, columns = 30, lines = 20;
    constexpr int cellW = 8, cellH = 12;
    QImage image(edge, edge, QImage::Format_RGBA8888);
    if (image.isNull()) return {};
    image.fill(Qt::white);
    int line = 0, column = 0;
    for (const QChar qc : text) {
        const ushort u = qc.unicode();
        if (u == '\r') continue;
        if (u == '\n') {
            if (++line >= lines) break;
            column = 0;
            continue;
        }
        if (u == '\t') {
            const int next = (column / 4 + 1) * 4;
            while (column < next) {
                if (column >= columns) {
                    if (++line >= lines) return image;
                    column = 0;
                }
                ++column;
            }
            continue;
        }
        if (column >= columns) {
            if (++line >= lines) break;
            column = 0;
        }
        quint8 glyph[5];
        glyphPattern(u, glyph);
        const int x0 = margin + column * cellW;
        const int y0 = margin + line * cellH;
        for (int gy = 0; gy < 5; ++gy)
            for (int gx = 0; gx < 3; ++gx)
                if (glyph[gy] & (1 << (2 - gx)))
                    for (int sy = 0; sy < scale; ++sy) {
                        uchar* row = image.scanLine(y0 + gy * scale + sy) + (x0 + gx * scale) * 4;
                        for (int sx = 0; sx < scale; ++sx) {
                            row[sx * 4] = 32;
                            row[sx * 4 + 1] = 32;
                            row[sx * 4 + 2] = 32;
                            row[sx * 4 + 3] = 255;
                        }
                    }
        ++column;
    }
    image.setColorSpace(QColorSpace::SRgb);
    return image;
}
bool desktopEntry(const QString& text) {
    qsizetype i = 0;
    while (i < text.size() && text[i].isSpace()) ++i;
    return text.mid(i).startsWith(QStringLiteral("[Desktop Entry]"), Qt::CaseInsensitive);
}
bool hasAt(const QByteArray& bytes, qsizetype pos, const char* literal) {
    const auto length = qsizetype(std::strlen(literal));
    return pos >= 0 && pos + length <= bytes.size()
        && std::memcmp(bytes.constData() + pos, literal, size_t(length)) == 0;
}
bool isSvgDocument(const QByteArray& bytes) {
    const auto space = [](char c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; };
    qsizetype pos = 0;
    if (bytes.size() >= 3 && uchar(bytes[0]) == 0xef && uchar(bytes[1]) == 0xbb && uchar(bytes[2]) == 0xbf)
        pos = 3;
    for (;;) {
        while (pos < bytes.size() && space(bytes[pos])) ++pos;
        if (hasAt(bytes, pos, "<?")) {
            const auto end = bytes.indexOf("?>", pos + 2);
            if (end < 0) return false;
            pos = end + 2;
            continue;
        }
        if (hasAt(bytes, pos, "<!--")) {
            const auto end = bytes.indexOf("-->", pos + 4);
            if (end < 0) return false;
            pos = end + 3;
            continue;
        }
        if (hasAt(bytes, pos, "<!DOCTYPE") || hasAt(bytes, pos, "<!doctype")) return true;
        break;
    }
    if (!hasAt(bytes, pos, "<svg")) return false;
    const qsizetype next = pos + 4;
    return next < bytes.size() && (space(bytes[next]) || bytes[next] == '>' || bytes[next] == '/');
}
const char* svgProblem(const QByteArray& bytes) {
    if (bytes.size() > maxSvgInput) return "image_input_too_large";
    QStringDecoder decoder(QStringDecoder::Utf8);
    const QString text = decoder(bytes);
    if (decoder.hasError()) return "encoding_unsupported";
    for (const QChar c : text)
        if (c.unicode() < 0x20 && c != '\n' && c != '\r' && c != '\t') return "unsupported";
    int nodes = 0;
    for (const char byte : bytes)
        if (byte == '<' && ++nodes > maxSvgNodes) return "unsupported";
    const QByteArray lower = bytes.toLower();
    // No active content, external references, external styles or text/font loading.
    for (const char* forbidden : {"<!doctype", "<!entity", "<script", "<foreignobject", "<iframe",
             "<object", "<embed", "<image", "<use", "<text", "<tspan", "<textpath", "<flowroot",
             "@import", "expression(", "javascript:", "xml:base", "xml-stylesheet"}) {
        if (lower.contains(forbidden)) return "unsupported";
    }
    const auto isAlpha = [](char c) { return c >= 'a' && c <= 'z'; };
    const auto isAlphaNum = [](char c) { return (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9'); };
    const auto isSpace = [](char c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; };
    const auto isBoundary = [&](char c) { return isSpace(c) || c == '<' || c == '/' || c == '>' || c == ':'; };
    for (qsizetype i = 0; i + 2 < lower.size(); ++i) {
        if (lower[i] != 'o' || lower[i + 1] != 'n' || !isAlpha(lower[i + 2])) continue;
        if (i > 0 && !isBoundary(lower[i - 1])) continue;
        qsizetype j = i + 2;
        while (j < lower.size() && isAlphaNum(lower[j])) ++j;
        while (j < lower.size() && isSpace(lower[j])) ++j;
        if (j < lower.size() && lower[j] == '=') return "unsupported";
    }
    const auto externalAttribute = [&](const char* name) {
        const auto length = qsizetype(std::strlen(name));
        for (qsizetype i = 0; i + length < lower.size(); ++i) {
            if (std::memcmp(lower.constData() + i, name, size_t(length)) != 0) continue;
            if (i > 0 && !isBoundary(lower[i - 1])) continue;
            qsizetype j = i + length;
            while (j < lower.size() && isSpace(lower[j])) ++j;
            if (j >= lower.size() || lower[j] != '=') continue;
            ++j;
            while (j < lower.size() && isSpace(lower[j])) ++j;
            if (j >= lower.size()) return true;
            if (lower[j] != '#' && lower[j] != '"' && lower[j] != '\'') return true;
            if (lower[j] == '"' || lower[j] == '\'') {
                const char quote = lower[j++];
                if (j >= lower.size() || lower[j] != '#') return true;
                const auto end = lower.indexOf(quote, j);
                if (end < 0) return true;
            }
        }
        return false;
    };
    if (externalAttribute("href") || externalAttribute("src")) return "unsupported";
    for (qsizetype i = 0; i + 4 <= lower.size(); ++i) {
        if (std::memcmp(lower.constData() + i, "url(", 4) != 0) continue;
        qsizetype j = i + 4;
        while (j < lower.size() && isSpace(lower[j])) ++j;
        if (j < lower.size() && (lower[j] == '"' || lower[j] == '\'')) ++j;
        if (j >= lower.size() || lower[j] != '#') return "unsupported";
    }
    return nullptr;
}
QImage svgThumbnailImage(QFile& input, qint64 size, const QSize& target, QSize& sourceSize, const char*& code) {
    code = nullptr;
    if (size <= 0) { code = "unsupported"; return {}; }
    if (size > maxSvgInput) { code = "image_input_too_large"; return {}; }
    auto* mapped = input.map(0, size);
    if (!mapped) { code = "read_failed"; return {}; }
    const QByteArray bytes(reinterpret_cast<const char*>(mapped), qsizetype(size));
    input.unmap(mapped);
    if (!isSvgDocument(bytes)) { code = "unsupported"; return {}; }
    if (const char* problem = svgProblem(bytes)) { code = problem; return {}; }
    QBuffer buffer;
    buffer.setData(bytes);
    if (!buffer.open(QIODevice::ReadOnly)) { code = "read_failed"; return {}; }
    QImageReader reader(&buffer, "svg");
    reader.setAutoDetectImageFormat(false);
    const QSize original = reader.size();
    if (!original.isValid() || original.width() <= 0 || original.height() <= 0) {
        code = "decode_failed";
        return {};
    }
    if (original.width() > 65535 || original.height() > 65535
        || qint64(original.width()) * original.height() > maxPixels) {
        code = "image_too_large";
        return {};
    }
    const QSize scaled = original.scaled(target, Qt::KeepAspectRatio).expandedTo(QSize(1, 1));
    reader.setScaledSize(scaled);
    QImage image = reader.read();
    if (image.isNull()) { code = "decode_failed"; return {}; }
    if (qint64(image.width()) * image.height() > maxPixels) { code = "image_too_large"; return {}; }
    sourceSize = image.size();
    return image;
}
}
#include "font_preview.h"
#include "png_rows.h"
#ifdef HICS_MEDIA
#include "media_preview.h"
#endif
#include "image_actions.h"
extern "C" int hics_preview_facts(unsigned char);
int main(int argc, char** argv) {
    // Qt Gui smooth scaling otherwise starts a private thread pool after seccomp.
    // Keep full-quality scaling synchronous inside this already isolated worker.
    qputenv("QT_NO_GUI_THREADPOOL", "1");
    limit(RLIMIT_AS, 1024 * 1024 * 1024);
    limit(RLIMIT_CPU, 2);
    limit(RLIMIT_FSIZE, maxOutput);
    limit(RLIMIT_CORE, 0);
    // Never raise priority inherited from a more restrictive launcher.
    if (::getpriority(PRIO_PROCESS, 0) < 10) ::setpriority(PRIO_PROCESS, 0, 10);
    ::syscall(SYS_ioprio_set, IOPRIO_WHO_PROCESS, 0, IOPRIO_PRIO_VALUE(IOPRIO_CLASS_IDLE, 0));
    QCoreApplication app(argc, argv);
    const bool sniff = argc == 2 && QByteArray(argv[1]) == "--mime";
    if (sniff) {
        // Load shared-mime-info from the read-only system tree before open
        // is denied. No input bytes are consulted until both guards are up.
        g_free(g_content_type_guess("warm", reinterpret_cast<const guchar*>("abc"), 3, nullptr));
    } else {
        warmPlugins();
    }
    QImageReader::setAllocationLimit(128);
    closeAmbientDescriptors();
    limit(RLIMIT_NOFILE, 64);
    const bool testing = argc == 2 && QByteArray(argv[1]) == "--self-test-isolation";
    if (testing) {
        const auto io = ::syscall(SYS_ioprio_get, IOPRIO_WHO_PROCESS, 0);
        if (::getpriority(PRIO_PROCESS, 0) < 10 || io < 0 || IOPRIO_PRIO_CLASS(io) != IOPRIO_CLASS_IDLE)
            return 120;
        const auto bounded = [](decltype(RLIMIT_AS) resource, rlim_t maximum) {
            rlimit actual{};
            return ::getrlimit(resource, &actual) == 0 && actual.rlim_max <= maximum;
        };
        if (!bounded(RLIMIT_AS, 1ULL << 30) || !bounded(RLIMIT_CPU, 10)
            || !bounded(RLIMIT_FSIZE, 64ULL << 20) || !bounded(RLIMIT_CORE, 0)) return 120;
    }
    const bool bothClasses = argc == 2 && QByteArray(argv[1]) == "--thumbnail-source-all";
    const bool autoClasses = argc == 2 && QByteArray(argv[1]) == "--thumbnail-source-auto";
    const bool sourceThumbnail = bothClasses || autoClasses || (argc == 2 && QByteArray(argv[1]) == "--thumbnail-source");
    const bool thumbnail = sourceThumbnail || (argc == 2 && QByteArray(argv[1]) == "--thumbnail");
    qint64 previewLimit = maxPixels;
    const bool nativePixels = argc == 7 && QByteArray(argv[1]) == "--photo-region";
    int region[4]{};
    if (nativePixels) {
        for (int i = 0; i < 4; ++i) {
            bool valid = false;
            region[i] = QByteArray(argv[i+3]).toInt(&valid);
            if (!valid || region[i] < 0 || region[i] > 10000) return 121;
        }
        if (!region[0] || !region[1] || region[0] > 1600 || region[1] > 1200) return 121;
    }
    if (nativePixels || (argc == 3 && QByteArray(argv[1]) == "--preview-max-pixels")) {
        bool valid = false;
        previewLimit = QByteArray(argv[2]).toLongLong(&valid);
        if (!valid || previewLimit < 1 || previewLimit > maxPixels) return 121;
    }
    const QSize target = thumbnail ? QSize(256, 256) : QSize(1600, 1200);
    const bool landlocked = landlock();
    bool landlockFileDenied = false;
    if (testing && landlocked) {
        errno = 0;
        const int probe = ::open("/etc/passwd", O_RDONLY | O_CLOEXEC);
        landlockFileDenied = probe < 0 && errno == EACCES;
        if (probe >= 0) ::close(probe);
    }
    const bool filtered = seccomp();
    QByteArray isolation = qEnvironmentVariableIsSet("HICS_FM_PREVIEW_BWRAP") ? "bwrap" : "";
    if (filtered) { if (!isolation.isEmpty()) isolation += '+'; isolation += "seccomp"; }
    if (landlocked) { if (!isolation.isEmpty()) isolation += '+'; isolation += "landlock"; }
    if (isolation.isEmpty()) isolation = "none";
    if (!writeAll(QByteArray("S:") + isolation + '\n')) return 121;
    if (testing) return isolationTest(landlocked, filtered, landlockFileDenied);
    if (!filtered || !landlocked) return error("sandbox_failed");
    QFile input;
    if (!input.open(STDIN_FILENO, QIODevice::ReadOnly, QFileDevice::DontCloseHandle)) return error("read_failed");
    struct stat before{};
    if (::fstat(STDIN_FILENO, &before) != 0 || !S_ISREG(before.st_mode)) return error("not_regular");
    if (argc > 1 && QByteArray(argv[1]) == "--image-action")
        return imageAction(input, before.st_size, app.arguments());
    if (argc == 2 && QByteArray(argv[1]) == "--privacy-facts") return hics_preview_facts(3);
    if (argc == 2 && QByteArray(argv[1]) == "--rename-facts") return hics_preview_facts(2);
    if (argc == 2 && (QByteArray(argv[1]) == "--facts" || QByteArray(argv[1]) == "--facts-gps"))
        return hics_preview_facts(QByteArray(argv[1]) == "--facts-gps" ? 1 : 0);
    if (sniff) {
        // One display basename and a bounded prefix, never a path or a full file.
        if (before.st_size < 3 || before.st_size > 4096 + 1 + 8192) return error("invalid_mime_frame");
        const auto frame = input.read(before.st_size);
        const auto split = frame.indexOf('\0');
        const auto count = frame.size() - split - 1;
        if (frame.size() != before.st_size || split < 1 || split > 4096 ||
            count < 1 || count > 8192 || frame.first(split).contains('/'))
            return error("invalid_mime_frame");
        auto *guess = g_content_type_guess(frame.constData(),
            reinterpret_cast<const guchar*>(frame.constData() + split + 1), count, nullptr);
        const QByteArray mime(guess);
        g_free(guess);
        if (mime.isEmpty() || mime.size() > 255) return error("invalid_mime_type");
        return writeAll(QByteArray("M:") + mime) ? 0 : 121;
    }
#ifdef HICS_MEDIA
    int position = -1;
    if (argc == 3 && QByteArray(argv[1]) == "--video-position") {
        bool valid = false;
        position = QByteArray(argv[2]).toInt(&valid);
        if (!valid || position < 0 || position > 10000) return error("invalid_position");
    }
    return media::render(input,before.st_size,target,thumbnail,position);
#endif
    // Sniff raster signatures ourselves: QImageReader's plugin probing on arbitrary
    // text can hand attacker-controlled bytes to format plugins that allocate based
    // on a fake header (observed kimg_tim crashing the helper). Only explicitly
    // recognized rasters reach the raster image decoder; validated text/SVG
    // thumbnails use their own bounded, link-free paths.
    const QByteArray head = input.peek(16);
    if (!input.seek(0)) return error("read_failed");
    QByteArray format;
    if (head.startsWith("\x89PNG\r\n\x1a\n")) format = "png";
    else if (head.startsWith("\xff\xd8\xff")) format = "jpeg";
    else if (head.startsWith("GIF87a") || head.startsWith("GIF89a")) format = "gif";
    else if (head.startsWith("BM")) format = "bmp";
    else if (head.size() >= 12 && head.startsWith("RIFF") && head.mid(8, 4) == "WEBP") format = "webp";
    else if (head.size() >= 12 && head.mid(4, 4) == "ftyp"
             && (head.mid(8, 4) == "avif" || head.mid(8, 4) == "avis")) format = "avif";
    QImage image;
    QSize originalSize;
    if (nativePixels && format.isEmpty()) return error("unsupported");
    if (font_preview::signature(head)) {
        if (!filtered || !landlocked || before.st_size > (32LL << 20))
            return error("unsupported");
        const auto font = input.read(before.st_size);
        if (font.size() != before.st_size) return error("read_failed");
        image = font_preview::sample(font, target.width());
        if (image.isNull()) return error("decode_failed");
        originalSize = image.size();
    } else if (format.isEmpty()) {
        if (before.st_size == 0) {
            if (thumbnail) return error("unsupported");
            return text(input, before.st_size);
        }
        if (!thumbnail) {
            // SVG/HTML/archives are never rendered or executed. Text is displayed as plain text.
            return text(input, before.st_size);
        }
        // Only bounded, validated text/SVG reaches these thumbnail renderers. SVG fixtures
        // with external links or active content are rejected as unsupported.
        const auto probeSize = std::min(qint64(before.st_size), qint64(4096));
        auto* probe = input.map(0, probeSize);
        if (!probe) return error("read_failed");
        const QByteArray headBytes(reinterpret_cast<const char*>(probe), qsizetype(probeSize));
        input.unmap(probe);
        if (isSvgDocument(headBytes)) {
            const char* code = nullptr;
            image = svgThumbnailImage(input, before.st_size, target, originalSize, code);
            if (image.isNull()) return error(code ? code : "decode_failed");
        } else {
            const char* code = nullptr;
            QString decoded;
            bool truncated = false;
            if (!decodeText(input, before.st_size, decoded, truncated, code))
                return error(code ? code : "read_failed");
            (void)truncated;
            if (desktopEntry(decoded)) return error("unsupported");
            image = textThumbnailImage(decoded);
            if (image.isNull()) return error("decode_failed");
            originalSize = image.size();
        }
    } else {
        QImageReader reader(&input);
        reader.setFormat(format);
        reader.setAutoDetectImageFormat(false);
        reader.setAutoTransform(true);
        if (!raster(format)) return error("unsupported");
        if (before.st_size > maxImageInput) return error("image_input_too_large");
        originalSize = reader.size();
        if (originalSize.isEmpty()) return error("decode_failed");
        if (qint64(originalSize.width()) * originalSize.height() > maxPixels)
            return error("image_too_large");
        if (!thumbnail && qint64(originalSize.width()) * originalSize.height() > previewLimit)
            return error("image_too_large");
        // The JPEG plugin selects a reduced IDCT. Leave the final resample
        // until after the EXIF transform, including portrait axis swaps.
        QSize bounds = target;
        if (reader.transformation() & QImageIOHandler::TransformationRotate90) bounds.transpose();
        auto scaled = originalSize.scaled(bounds, Qt::KeepAspectRatio).expandedTo(QSize(1,1));
        if (format == "jpeg") {
            int divisor = 1;
            while (divisor < 8 && originalSize.width()/(2*divisor) >= scaled.width()
                   && originalSize.height()/(2*divisor) >= scaled.height()) divisor *= 2;
            scaled = QSize(originalSize.width()/divisor, originalSize.height()/divisor);
        }
        if (!nativePixels && (scaled.width() < originalSize.width() || scaled.height() < originalSize.height()))
            reader.setScaledSize(scaled);
        if (thumbnail && format=="png" && originalSize != scaled && originalSize.width() >= scaled.width())
            image=PngRows().decode(input,originalSize,scaled);
        else image=reader.read();
        if (image.isNull()) return error("decode_failed");
    }
    // Crop only after EXIF orientation. Both panes use the same normalized
    // position on their respective scroll ranges, independent of aspect ratio.
    if (nativePixels) {
        const int width = std::min(region[0], image.width());
        const int height = std::min(region[1], image.height());
        const auto x = qint64(image.width() - width) * region[2] / 10000;
        const auto y = qint64(image.height() - height) * region[3] / 10000;
        image = image.copy(int(x), int(y), width, height);
        if (image.isNull()) return error("decode_failed");
    }
    if (image.width() > target.width() || image.height() > target.height()) image = image.scaled(target, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    // Convert a declared colour space before stripping metadata; untagged raster input
    // is treated as sRGB for this initial preview path rather than inventing a profile.
    if (image.colorSpace().isValid()) image.convertToColorSpace(QColorSpace::SRgb);
    else image.setColorSpace(QColorSpace::SRgb);
    image = image.convertToFormat(QImage::Format_RGBA8888);
    // A fresh raster owns only pixels and the normalized colour space, never source text.
    QImage sanitized(image.size(), QImage::Format_RGBA8888);
    if (sanitized.isNull()) return error("decode_failed");
    for (int row = 0; row < image.height(); ++row)
        std::copy_n(image.constScanLine(row), image.width() * 4, sanitized.scanLine(row));
    sanitized.setColorSpace(QColorSpace::SRgb);
    image = std::move(sanitized);
    QByteArray png;
    QBuffer output(&png);
    if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "PNG")) return error("decode_failed");
    if (png.size() > (thumbnail ? 512 * 1024 : maxOutput) - 2) return error("output_too_large");
    const QByteArray dimensions = sourceThumbnail
        ? QByteArray("D:") + QByteArray::number(originalSize.width()) + ':'
            + QByteArray::number(originalSize.height()) + '\n' : QByteArray();
    // Optional normal-class raster from the same sanitized pixels, never a second
    // source decode. Small images can reuse the main output byte-for-byte.
    QByteArray extra;
    const bool smallSource = originalSize.width() < 256 && originalSize.height() < 256;
    if ((bothClasses || (autoClasses && smallSource)) && (image.width() > 128 || image.height() > 128)) {
        QByteArray normal;
        QBuffer buffer(&normal);
        if (buffer.open(QIODevice::WriteOnly)
            && image.scaled(128, 128, Qt::KeepAspectRatio, Qt::SmoothTransformation).save(&buffer, "PNG")
            && normal.size() + png.size() + 128 < 512 * 1024)
            extra = QByteArray("N:") + QByteArray::number(normal.size()) + '\n' + normal;
    }
    return writeAll(extra + dimensions + QByteArray("P\n") + png) ? 0 : 121;
}
