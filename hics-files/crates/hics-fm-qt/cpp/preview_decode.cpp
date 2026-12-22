// A standalone, resource-limited preview decoder. No user pathname crosses this boundary:
// descriptor 0 is a parent-opened regular file and descriptor 1 is the bounded result.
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

namespace {
constexpr qint64 maxText = 64 * 1024;
constexpr qint64 maxImageInput = 256 * 1024 * 1024;
constexpr qint64 maxOutput = 32 * 1024 * 1024;
constexpr qint64 maxPixels = 128 * 1000 * 1000;
constexpr int maxLines = 40;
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
int text(QFile& input, qint64 size) {
    const auto count = std::min(size, maxText);
    if (count == 0) return writeAll("T0\n") ? 0 : 121;
    // Mapping is bounded even for multi-gigabyte text. A concurrent truncate can terminate
    // this helper (SIGBUS), never the UI process; the parent treats that as a failed preview.
    auto* mapped = input.map(0, count);
    if (!mapped) return error("read_failed");
    QByteArray bytes(reinterpret_cast<const char*>(mapped), qsizetype(count));
    input.unmap(mapped);
    bool truncated = size > count;
    int lines = 0;
    for (qsizetype i = 0; i < bytes.size(); ++i) {
        if (bytes[i] == '\0') return error("unsupported");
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
    const QString decoded = decoder(bytes);
    if (decoder.hasError()) return error("encoding_unsupported");
    // Control bytes other than ordinary text whitespace make this a binary object.
    for (auto c : decoded) {
        if (c.unicode() < 0x20 && c != '\n' && c != '\r' && c != '\t') return error("unsupported");
    }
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
}
#include "png_rows.h"
#ifdef HICS_MEDIA
#include "media_preview.h"
#endif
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
    warmPlugins();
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
    if (argc == 3 && QByteArray(argv[1]) == "--preview-max-pixels") {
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
#ifdef HICS_MEDIA
    return media::render(input,before.st_size,target,thumbnail);
#endif
    // Sniff raster signatures ourselves: QImageReader's plugin probing on arbitrary
    // text can hand attacker-controlled bytes to format plugins that allocate based
    // on a fake header (observed kimg_tim crashing the helper). Only explicitly
    // recognized rasters ever reach the image decoder; everything else is text.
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
    if (format.isEmpty()) {
        if (thumbnail) return error("unsupported");
        // SVG/HTML/archives are never rendered or executed. Text is displayed as plain text.
        return text(input, before.st_size);
    }
    QImageReader reader(&input);
    reader.setFormat(format);
    reader.setAutoDetectImageFormat(false);
    reader.setAutoTransform(true);
    if (!raster(format)) return error("unsupported");
    if (before.st_size > maxImageInput) return error("image_input_too_large");
    const auto originalSize = reader.size();
    if (!originalSize.isValid() || qint64(originalSize.width()) * originalSize.height() > maxPixels)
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
    if (scaled.width() < originalSize.width() || scaled.height() < originalSize.height()) reader.setScaledSize(scaled);
    QImage image;
    if (thumbnail && format=="png" && originalSize != scaled && originalSize.width() >= scaled.width())
        image=PngRows().decode(input,originalSize,scaled);
    else image=reader.read();
    if (image.isNull()) return error("decode_failed");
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
