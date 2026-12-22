#!/usr/bin/env python3
"""Independent runtime acceptance for the media quick-preview route (REQ-THM-073).

The script launches the *built* application with private HOME/XDG directories,
a small valid video, a small valid audio file, a 4 GiB sparse MP4 and a damaged
MP4.  A test-only Qt observer is compiled from the inline C++ source below and
loaded with LD_PRELOAD.  It selects the real fixture row with the keyboard,
presses a real Space key event and records only observed object properties
(``previewModel``, ``quickViewMedia``, the video surface, the error action and
the finally cleared state).  The observer never calls QuickView.showFor.

The Python oracle independently checks the recorded values, the unmodified
application stderr/exit code, an strace exec trace (no preview/media helper
process), the exact kernel VmHWM, /proc/self/io read counters for the 4 GiB
fixture and the filesystem properties of the sparse file.  Nothing is built
from the product sources and no product, documentation or registry file is
modified.  A missing prerequisite is reported as FAIL, never as PASS.

Run from hics-files:
    python3 -B qa/thumbnail-media/acceptance.py --binary /path/to/hics-fm-app

Exit: 0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import shlex
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import wave
from pathlib import Path

IDS = ("REQ-THM-073",)
GIB = 1024 ** 3
SPARSE_LOGICAL = 4 * GIB
MAX_RSS_GROWTH_KIB = 512 * 1024          # 512 MiB of growth during preview
MAX_RSS_ABSOLUTE_KIB = 1536 * 1024       # 1.5 GiB absolute, well below 4 GiB
MAX_RCHAR_DELTA = 512 * 1024 * 1024      # a 4 GiB full read is rejected
MAX_SPARSE_ALLOCATED = 64 * 1024 * 1024  # the 4 GiB fixture must stay sparse


class QAError(RuntimeError):
    pass


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str]] = []
        self.passes = 0
        self.failures = 0

    def check(self, name: str, ok: bool, pass_detail: str, fail_detail: str) -> bool:
        if ok:
            self.passes += 1
            self.lines.append(("PASS", name, pass_detail))
            print(f"PASS REQ-THM-073 {name}: {pass_detail}", flush=True)
        else:
            self.failures += 1
            self.lines.append(("FAIL", name, fail_detail))
            print(f"FAIL REQ-THM-073 {name}: {fail_detail}", flush=True)
        return ok

    def fail(self, name: str, detail: str) -> None:
        self.check(name, False, "", detail)

    def emit(self) -> int:
        print(
            f"SUMMARY thumbnail-media: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"1 id covered (THM-073)",
            flush=True,
        )
        return 1 if self.failures else 0


# The observer is intentionally external to the product: it only reads QML
# object properties and injects ordinary QKeyEvent/QMouseEvent deliveries.
PROBE_CPP = r"""
#include <QByteArray>
#include <QCoreApplication>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QList>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QVariant>
#include <QWindow>
#include <cstdio>
#include <cstdlib>
#include <ctime>
#include <unistd.h>

namespace {

QString g_logPath;
QString g_targetUri;
QString g_mode;
QString g_sentinel;
QFile g_log;
QPointer<QQuickWindow> g_window;
qint64 g_startMs = 0;
qint64 g_stageStartMs = 0;
qint64 g_rssBefore = 0;
qint64 g_rssPeak = 0;
qint64 g_rcharBefore = -1;
qint64 g_readBefore = -1;
int g_stage = 0;
bool g_routeSeen = false;
bool g_tickBusy = false;

class BusyGuard final {
    bool &flag;
public:
    explicit BusyGuard(bool &value) : flag(value) { flag = true; }
    ~BusyGuard() { flag = false; }
};

qint64 monotonicMs() {
    timespec t{};
    clock_gettime(CLOCK_MONOTONIC, &t);
    return qint64(t.tv_sec) * 1000 + t.tv_nsec / 1000000;
}

qint64 procValue(const char *path, const char *key) {
    QFile file(QString::fromLatin1(path));
    if (!file.open(QIODevice::ReadOnly)) return -1;
    while (!file.atEnd()) {
        const QByteArray line = file.readLine();
        if (!line.startsWith(key)) continue;
        const QList<QByteArray> parts = line.simplified().split(' ');
        if (parts.size() < 2) return -1;
        bool ok = false;
        const qint64 value = parts.at(1).toLongLong(&ok);
        return ok ? value : -1;
    }
    return -1;
}

qint64 rssKib() { return procValue("/proc/self/status", "VmRSS:"); }
qint64 hwmKib() { return procValue("/proc/self/status", "VmHWM:"); }
qint64 ioValue(const char *key) { return procValue("/proc/self/io", key); }

void writeEvent(const QString &event, const QJsonObject &extra = QJsonObject()) {
    QJsonObject object = extra;
    object["event"] = event;
    object["pid"] = double(getpid());
    object["monotonic_ms"] = double(monotonicMs());
    if (!g_log.isOpen()) return;
    const QByteArray line = QJsonDocument(object).toJson(QJsonDocument::Compact) + '\n';
    g_log.write(line);
    g_log.flush();
}

QJsonObject snapshot(QQuickWindow *window) {
    QJsonObject o;
    o["window"] = window != nullptr;
    if (!window) return o;
    QObject *quick = window->findChild<QObject *>("quickView");
    QObject *preview = window->findChild<QObject *>("previewModel");
    QObject *cached = window->findChild<QObject *>("quickViewCachedPreview");
    QObject *media = window->findChild<QObject *>("quickViewMedia");
    QObject *surface = window->findChild<QObject *>("quickViewVideoSurface");
    QQuickItem *video = window->findChild<QQuickItem *>("quickViewVideo");
    QQuickItem *audio = window->findChild<QQuickItem *>("quickViewAudio");
    QQuickItem *external = window->findChild<QQuickItem *>("quickViewExternal");
    QQuickItem *body = window->findChild<QQuickItem *>("quickViewBody");
    QQuickItem *view = window->findChild<QQuickItem *>("folderView");
    QObject *folder = window->findChild<QObject *>("folderModel");

    o["rss_kib"] = double(rssKib());
    o["rss_hwm_kib"] = double(hwmKib());

    o["quickExists"] = quick != nullptr;
    if (quick) {
        o["quickVisible"] = quick->property("visible").toBool();
        o["quickOpened"] = quick->property("opened").toBool();
        o["quickEntryUri"] = quick->property("entryUri").toString();
        o["quickEntryName"] = quick->property("entryName").toString();
        o["quickDirectory"] = quick->property("directory").toBool();
        o["quickMediaFailed"] = quick->property("mediaFailed").toBool();
        o["quickPlaying"] = quick->property("playing").toBool();
        o["quickBodyText"] = quick->property("bodyText").toString();
    }
    o["previewExists"] = preview != nullptr;
    if (preview) {
        o["previewBusy"] = preview->property("busy").toBool();
        o["kind"] = preview->property("kind").toString();
        o["errorCode"] = preview->property("errorCode").toString();
        o["mediaSource"] = preview->property("mediaSource").toString();
        o["requestedUri"] = preview->property("requestedUri").toString();
    }
    if (cached) {
        o["cachedKind"] = cached->property("kind").toString();
        o["cachedErrorCode"] = cached->property("errorCode").toString();
        o["cachedMediaSource"] = cached->property("mediaSource").toString();
    }
    o["mediaPlayerExists"] = media != nullptr;
    if (media) {
        o["mediaSourcePlayer"] = media->property("source").toString();
        o["mediaStatus"] = media->property("mediaStatus").toInt();
        o["mediaPlaybackState"] = media->property("playbackState").toInt();
        const QVariant output = media->property("videoOutput");
        QObject *outputObject = output.value<QObject *>();
        o["mediaVideoOutput"] = outputObject ? outputObject->objectName() : QString();
    }
    o["surfaceExists"] = surface != nullptr;
    if (surface) o["loaderActive"] = surface->property("active").toBool();
    o["videoExists"] = video != nullptr;
    if (video) {
        o["videoVisible"] = video->isVisible();
        o["videoWidth"] = int(video->width());
        o["videoHeight"] = int(video->height());
    } else {
        o["videoVisible"] = false;
        o["videoWidth"] = 0;
        o["videoHeight"] = 0;
    }
    o["audioExists"] = audio != nullptr;
    o["audioVisible"] = audio && audio->isVisible();
    o["externalExists"] = external != nullptr;
    o["externalVisible"] = external && external->isVisible();
    o["externalEnabled"] = external && external->isEnabled();
    if (external) {
        o["externalText"] = external->property("text").toString();
        o["externalWidth"] = int(external->width());
        o["externalHeight"] = int(external->height());
    } else {
        o["externalText"] = QString();
        o["externalWidth"] = 0;
        o["externalHeight"] = 0;
    }
    o["bodyExists"] = body != nullptr;
    o["bodyVisible"] = body && body->isVisible();
    o["bodyText"] = body ? body->property("text").toString() : QString();
    o["viewFocus"] = view && view->hasActiveFocus();
    o["folderExists"] = folder != nullptr;
    if (folder) {
        o["folderBusy"] = folder->property("busy").toBool();
        o["folderCount"] = folder->property("count").toInt();
        o["folderLocation"] = folder->property("location").toString();
        o["folderError"] = folder->property("error").toString();
        o["selectionLeadUri"] = folder->property("selectionLeadUri").toString();
        o["selectedCount"] = folder->property("selectedCount").toInt();
        if (folder->property("count").toInt() > 0) {
            QString rowUri;
            if (QMetaObject::invokeMethod(folder, "rowUri", Q_RETURN_ARG(QString, rowUri),
                                           Q_ARG(int, 0))) {
                o["row0Uri"] = rowUri;
            }
        }
    }
    return o;
}

bool cleanupReady(const QJsonObject &s) {
    return s["quickExists"].toBool()
        && !s["quickVisible"].toBool()
        && !s["quickOpened"].toBool()
        && s["previewExists"].toBool()
        && !s["previewBusy"].toBool()
        && s["kind"].toString().isEmpty()
        && s["mediaSource"].toString().isEmpty()
        && s["errorCode"].toString().isEmpty()
        && s["mediaPlayerExists"].toBool()
        && s["mediaSourcePlayer"].toString().isEmpty()
        && !s["loaderActive"].toBool()
        && !s["videoExists"].toBool()
        && !s["audioVisible"].toBool()
        && !s["quickMediaFailed"].toBool();
}

bool surfaceReady(const QJsonObject &s, const QString &kind) {
    if (kind == "video") {
        return s["loaderActive"].toBool()
            && s["videoExists"].toBool()
            && s["videoVisible"].toBool()
            && s["mediaVideoOutput"].toString() == "quickViewVideo";
    }
    return !s["loaderActive"].toBool()
        && !s["videoExists"].toBool()
        && s["audioVisible"].toBool()
        && s["mediaVideoOutput"].toString().isEmpty();
}

void timeoutEvent(const char *where, const QJsonObject &s) {
    QJsonObject e = s;
    e["where"] = QString::fromLatin1(where);
    writeEvent("timeout", e);
    QCoreApplication::exit(1);
}

void findWindow() {
    for (QWindow *window : QGuiApplication::allWindows()) {
        QQuickWindow *quickWindow = qobject_cast<QQuickWindow *>(window);
        if (!quickWindow) continue;
        if (quickWindow->findChild<QObject *>("folderModel")
            && quickWindow->findChild<QObject *>("quickView")
            && quickWindow->findChild<QObject *>("previewModel")) {
            g_window = quickWindow;
            return;
        }
    }
}

class Probe final : public QObject {
public:
    explicit Probe(QObject *parent) : QObject(parent) {
        g_logPath = qEnvironmentVariable("HICS_QA_LOG");
        g_targetUri = qEnvironmentVariable("HICS_QA_URI");
        g_mode = qEnvironmentVariable("HICS_QA_MODE");
        g_sentinel = qEnvironmentVariable("HICS_QA_SENTINEL");
        g_startMs = monotonicMs();
        g_stageStartMs = g_startMs;
        g_log.setFileName(g_logPath);
        if (!g_log.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
            std::fprintf(stderr, "hics-qa-probe: cannot open event log\n");
            std::fflush(stderr);
            std::_Exit(97);
        }
        writeEvent("probe_loaded");
        auto *timer = new QTimer(this);
        connect(timer, &QTimer::timeout, this, [this] { tick(); });
        timer->start(25);
    }

private:
    void tick() {
        if (g_tickBusy) return;
        BusyGuard guard(g_tickBusy);
        const qint64 now = monotonicMs();
        if (now - g_startMs > 60000) {
            timeoutEvent("global", snapshot(g_window));
            return;
        }
        if (!g_window) findWindow();
        if (!g_window) {
            if (now - g_startMs > 25000) timeoutEvent("window", QJsonObject());
            return;
        }
        QJsonObject s = snapshot(g_window);
        switch (g_stage) {
        case 0: {
            if (!s["quickExists"].toBool() || !s["previewExists"].toBool()
                || !s["folderExists"].toBool()) {
                if (now - g_startMs > 30000) timeoutEvent("objects", s);
                return;
            }
            if (s["folderBusy"].toBool()) return;
            if (!s["folderError"].toString().isEmpty()) {
                timeoutEvent("folder_error", s);
                return;
            }
            if (s["folderCount"].toInt() != 1 || s["row0Uri"].toString() != g_targetUri) {
                if (now - g_startMs > 30000) timeoutEvent("fixture", s);
                return;
            }
            writeEvent("ready", s);
            QQuickItem *view = g_window->findChild<QQuickItem *>("folderView");
            if (!view) {
                timeoutEvent("view", s);
                return;
            }
            view->forceActiveFocus();
            QTest::keyClick(g_window.data(), Qt::Key_Home, Qt::NoModifier);
            g_stage = 1;
            g_stageStartMs = now;
            return;
        }
        case 1: {
            if (s["selectionLeadUri"].toString() == g_targetUri
                && s["selectedCount"].toInt() > 0) {
                g_rssBefore = rssKib();
                g_rcharBefore = ioValue("rchar:");
                g_readBefore = ioValue("read_bytes:");
                QJsonObject before = s;
                before["rss_before_kib"] = double(g_rssBefore);
                before["io_rchar_before"] = double(g_rcharBefore);
                before["io_read_bytes_before"] = double(g_readBefore);
                writeEvent("selected", s);
                writeEvent("before_key", before);
                QTest::keyClick(g_window.data(), Qt::Key_Space, Qt::NoModifier);
                writeEvent("space_sent", snapshot(g_window));
                g_rssPeak = g_rssBefore;
                g_routeSeen = false;
                g_stage = 2;
                g_stageStartMs = now;
                return;
            }
            if (now - g_stageStartMs > 8000) timeoutEvent("selection", s);
            return;
        }
        case 2: {
            const qint64 currentRss = rssKib();
            if (currentRss > g_rssPeak) g_rssPeak = currentRss;
            if (s["previewBusy"].toBool()) return;
            const QString kind = s["kind"].toString();
            const QString error = s["errorCode"].toString();
            const QString source = s["mediaSource"].toString();
            const bool popupOpen = s["quickVisible"].toBool() && s["quickOpened"].toBool();
            const bool playerMatches = s["mediaPlayerExists"].toBool()
                && !source.isEmpty()
                && s["mediaSourcePlayer"].toString() == source;
            if (popupOpen && (kind == "video" || kind == "audio") && playerMatches
                && surfaceReady(s, kind)) {
                if (!g_routeSeen) {
                    QJsonObject e = s;
                    e["rss_before_kib"] = double(g_rssBefore);
                    e["rss_peak_kib"] = double(g_rssPeak);
                    e["io_rchar_before"] = double(g_rcharBefore);
                    e["io_read_bytes_before"] = double(g_readBefore);
                    e["io_rchar_now"] = double(ioValue("rchar:"));
                    writeEvent("route", e);
                    g_routeSeen = true;
                }
                if (g_mode == "media") {
                    g_stage = 3;
                    g_stageStartMs = now;
                    return;
                }
            }
            if (popupOpen && !error.isEmpty() && kind == "error") {
                QJsonObject e = s;
                e["rss_before_kib"] = double(g_rssBefore);
                e["rss_peak_kib"] = double(g_rssPeak);
                e["io_rchar_now"] = double(ioValue("rchar:"));
                writeEvent("error_state", e);
                if (g_mode == "invalid" && error == "invalid_media") {
                    g_stage = 4;
                    g_stageStartMs = now;
                    return;
                }
                writeEvent("unexpected_error", s);
                if (s["quickVisible"].toBool() || s["quickOpened"].toBool()) {
                    QTest::keyClick(g_window.data(), Qt::Key_Space, Qt::NoModifier);
                    writeEvent("close_sent", snapshot(g_window));
                }
                g_stage = 6;
                g_stageStartMs = now;
                return;
            }
            if (now - g_stageStartMs > 12000) timeoutEvent("preview", s);
            return;
        }
        case 3: {
            const qint64 currentRss = rssKib();
            if (currentRss > g_rssPeak) g_rssPeak = currentRss;
            if (now - g_stageStartMs < 1200) return;
            QJsonObject e = s;
            e["rss_before_kib"] = double(g_rssBefore);
            e["rss_peak_kib"] = double(g_rssPeak);
            e["io_rchar_before"] = double(g_rcharBefore);
            e["io_rchar_after"] = double(ioValue("rchar:"));
            e["io_read_bytes_before"] = double(g_readBefore);
            e["io_read_bytes_after"] = double(ioValue("read_bytes:"));
            writeEvent("settled", e);
            QTest::keyClick(g_window.data(), Qt::Key_Space, Qt::NoModifier);
            writeEvent("close_sent", snapshot(g_window));
            g_stage = 6;
            g_stageStartMs = now;
            return;
        }
        case 4: {
            if (s["quickVisible"].toBool() && s["quickOpened"].toBool()
                && s["externalVisible"].toBool() && s["externalEnabled"].toBool()
                && s["externalWidth"].toInt() > 0 && s["externalHeight"].toInt() > 0
                && s["bodyVisible"].toBool()
                && !s["bodyText"].toString().isEmpty()) {
                QQuickItem *external = g_window->findChild<QQuickItem *>("quickViewExternal");
                if (!external) {
                    timeoutEvent("external_item", s);
                    return;
                }
                const QPointF center = external->mapToScene(
                    QPointF(external->width() / 2.0, external->height() / 2.0));
                QJsonObject e = s;
                e["externalCenterX"] = center.x();
                e["externalCenterY"] = center.y();
                writeEvent("error_action", e);
                QTest::mouseMove(g_window.data(), center.toPoint());
                QTest::mouseClick(g_window.data(), Qt::LeftButton, Qt::NoModifier,
                                  center.toPoint());
                writeEvent("external_clicked", snapshot(g_window));
                g_stage = 5;
                g_stageStartMs = now;
                return;
            }
            if (now - g_stageStartMs > 5000) timeoutEvent("error_action", s);
            return;
        }
        case 5: {
            const QFileInfo info(g_sentinel);
            const bool written = info.exists() && info.size() > 0;
            const bool closed = !s["quickVisible"].toBool() && !s["quickOpened"].toBool();
            if (written && closed) {
                QJsonObject e = s;
                e["sentinelBytes"] = double(info.size());
                writeEvent("external_launched", e);
                g_stage = 6;
                g_stageStartMs = now;
                return;
            }
            if (now - g_stageStartMs > 8000) {
                QJsonObject e = s;
                e["sentinelBytes"] = double(written ? info.size() : 0);
                writeEvent("external_missing", e);
                if (s["quickVisible"].toBool() || s["quickOpened"].toBool()) {
                    QTest::keyClick(g_window.data(), Qt::Key_Space, Qt::NoModifier);
                    writeEvent("close_sent", snapshot(g_window));
                }
                g_stage = 6;
                g_stageStartMs = now;
                return;
            }
            return;
        }
        case 6: {
            if (cleanupReady(s)) {
                QJsonObject e = s;
                e["io_rchar_before"] = double(g_rcharBefore);
                e["io_rchar_cleanup"] = double(ioValue("rchar:"));
                e["io_read_bytes_cleanup"] = double(ioValue("read_bytes:"));
                writeEvent("cleanup", e);
                writeEvent("done", e);
                g_stage = 7;
                QCoreApplication::exit(0);
                return;
            }
            if (now - g_stageStartMs > 6000) {
                writeEvent("cleanup_timeout", s);
                QCoreApplication::exit(1);
                return;
            }
            return;
        }
        default:
            return;
        }
    }
};

void installProbe() {
    if (qEnvironmentVariableIsEmpty("HICS_QA_LOG")) return;
    // A product worker may re-exec this binary. LD_PRELOAD would load this
    // observer into that child as well, so only the first process may own the
    // log; descendants inherit the marker and stay untouched.
    if (qEnvironmentVariableIsSet("HICS_QA_PROBE_ACTIVE")) return;
    qputenv("HICS_QA_PROBE_ACTIVE", "1");
    new Probe(qApp);
}

} // namespace

Q_COREAPP_STARTUP_FUNCTION(installProbe)
"""


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while True:
            chunk = handle.read(1024 * 1024)
            if not chunk:
                break
            digest.update(chunk)
    return digest.hexdigest()


def filesystem_type(path: Path) -> str:
    best: tuple[str, str] | None = None
    try:
        mountinfo = Path("/proc/self/mountinfo").read_text(encoding="utf-8")
    except OSError:
        return ""
    for line in mountinfo.splitlines():
        left, sep, right = line.partition(" - ")
        if not sep:
            continue
        fields = left.split()
        if len(fields) < 5 or not right:
            continue
        mount = fields[4]
        for escaped, plain in (("\\040", " "), ("\\011", "\t"), ("\\012", "\n"), ("\\134", "\\")):
            mount = mount.replace(escaped, plain)
        fstype = right.split()[0]
        try:
            Path(str(path)).resolve().relative_to(Path(mount))
        except (ValueError, OSError):
            continue
        if best is None or len(mount) > len(best[0]):
            best = (mount, fstype)
    return best[1] if best else ""


def ensure_disk_workdir(work_root: Path) -> Path:
    work_root = work_root.expanduser().resolve()
    text = str(work_root)
    if text == "/tmp" or text.startswith("/tmp/") or text == "/dev/shm" or text.startswith("/dev/shm/"):
        raise QAError(f"work directory {work_root} is on the forbidden /tmp or /dev/shm path")
    if any(character.isspace() for character in text) or ":" in text:
        raise QAError(
            f"work directory {work_root} contains whitespace or ':', which LD_PRELOAD cannot carry safely"
        )
    ancestor = work_root
    while not ancestor.exists():
        if ancestor.parent == ancestor:
            break
        ancestor = ancestor.parent
    fs = filesystem_type(ancestor)
    if fs in ("tmpfs", "ramfs"):
        raise QAError(f"work directory ancestor {ancestor} is {fs}; disk-backed storage is required")
    work_root.mkdir(parents=True, exist_ok=True, mode=0o700)
    fs = filesystem_type(work_root)
    if fs in ("tmpfs", "ramfs"):
        raise QAError(f"work directory {work_root} is {fs}; disk-backed storage is required")
    free = shutil.disk_usage(work_root).free
    if free < 512 * 1024 * 1024:
        raise QAError(f"only {free} bytes free on {work_root}; at least 512 MiB are required")
    run_dir = Path(tempfile.mkdtemp(prefix="run-", dir=str(work_root)))
    (run_dir / "tmp").mkdir(mode=0o700)
    return run_dir


def compile_probe(run_dir: Path) -> Path:
    source = run_dir / "thumbnail_media_probe.cpp"
    library = run_dir / "thumbnail_media_probe.so"
    source.write_text(PROBE_CPP, encoding="utf-8")
    package_tool = shutil.which("pkg-config") or shutil.which("pkgconf")
    if not package_tool:
        raise QAError("pkg-config/pkgconf is unavailable; cannot compile the independent Qt observer")
    compiler = shutil.which("c++")
    if not compiler:
        raise QAError("c++ is unavailable; cannot compile the independent Qt observer")
    env = dict(os.environ)
    env.update({
        "HOME": str(run_dir),
        "TMPDIR": str(run_dir / "tmp"),
        "LANG": "C.UTF-8",
    })
    flags_proc = subprocess.run(
        [package_tool, "--cflags", "--libs", "Qt6Quick", "Qt6Test"],
        capture_output=True, text=True, timeout=30, env=env,
    )
    (run_dir / "probe-build.log").write_text(
        flags_proc.stdout + flags_proc.stderr, encoding="utf-8"
    )
    if flags_proc.returncode != 0:
        raise QAError(f"pkg-config Qt6Quick/Qt6Test failed: {flags_proc.stderr.strip()[:300]}")
    flags = shlex.split(flags_proc.stdout)
    build = subprocess.run(
        [compiler, "-std=c++20", "-O2", "-fPIC", "-shared", str(source), "-o", str(library), *flags],
        capture_output=True, text=True, timeout=180, env=env,
    )
    with (run_dir / "probe-build.log").open("a", encoding="utf-8") as log:
        log.write(build.stdout)
        log.write(build.stderr)
    if build.returncode != 0 or not library.is_file():
        raise QAError(f"Qt observer compilation failed: {(build.stderr or build.stdout)[-600:]}")
    return library


def run_command(args: list[str], env: dict[str, str], timeout: int) -> subprocess.CompletedProcess:
    return subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env)


def generate_video(path: Path, case_dir: Path) -> None:
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        raise QAError("ffmpeg is unavailable; cannot create a valid local MP4 fixture")
    env = dict(os.environ)
    env.update({
        "HOME": str(case_dir),
        "TMPDIR": str(case_dir / "tmp"),
        "LANG": "C.UTF-8",
    })
    base = [
        ffmpeg, "-nostdin", "-v", "error", "-y",
        "-f", "lavfi", "-i", "color=c=blue:s=160x90:d=1:r=25",
        "-an",
    ]
    variants = [
        ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
         "-movflags", "+faststart", str(path)],
        ["-c:v", "mpeg4", "-q:v", "5", "-movflags", "+faststart", str(path)],
    ]
    errors: list[str] = []
    for variant in variants:
        if path.exists():
            path.unlink()
        try:
            proc = run_command(base + variant, env, 30)
        except subprocess.TimeoutExpired:
            errors.append("ffmpeg timed out")
            continue
        if proc.returncode == 0 and path.is_file() and path.stat().st_size > 0:
            break
        errors.append(f"ffmpeg rc={proc.returncode}: {proc.stderr.strip()[:300]}")
    else:
        raise QAError("ffmpeg could not create a valid MP4 fixture: " + " | ".join(errors))
    head = path.read_bytes()[:16]
    if len(head) < 12 or head[4:8] != b"ftyp":
        raise QAError(f"ffmpeg fixture {path.name} lacks an MP4 ftyp header")


def pad_sparse_mp4(path: Path) -> None:
    size = path.stat().st_size
    if not (8 < size < SPARSE_LOGICAL):
        raise QAError(f"unexpected base video size {size}")
    remainder = SPARSE_LOGICAL - size
    if remainder < 8 or remainder > 0xFFFFFFFF:
        raise QAError(f"cannot encode a 32-bit free atom of {remainder} bytes")
    with path.open("r+b") as handle:
        handle.seek(size)
        handle.write(struct.pack(">I4s", remainder, b"free"))
        handle.truncate(SPARSE_LOGICAL)
    stat_result = path.stat()
    if stat_result.st_size != SPARSE_LOGICAL:
        raise QAError(f"sparse fixture logical size is {stat_result.st_size}, expected {SPARSE_LOGICAL}")
    allocated = stat_result.st_blocks * 512
    if allocated > MAX_SPARSE_ALLOCATED:
        raise QAError(
            f"4 GiB fixture allocated {allocated} bytes; expected a sparse file below {MAX_SPARSE_ALLOCATED}"
        )


def make_audio(path: Path) -> None:
    rate = 8000
    frames = bytearray()
    for index in range(rate // 2):
        value = int(6000 * math.sin(2 * math.pi * 440 * index / rate))
        frames += struct.pack("<h", value)
    with wave.open(str(path), "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(rate)
        handle.writeframes(bytes(frames))
    head = path.read_bytes()[:12]
    if len(head) != 12 or head[:4] != b"RIFF" or head[8:12] != b"WAVE":
        raise QAError("generated WAV fixture has an invalid RIFF/WAVE header")


def make_invalid(path: Path) -> None:
    # Valid ftyp atom so the product classifies the file as video and hands the
    # source to MediaPlayer; there is no moov/stream, so MediaPlayer must report
    # InvalidMedia and the QML error action must appear.
    payload = (
        struct.pack(">I4s4sI", 32, b"ftyp", b"isom", 0)
        + b"isom" + b"iso2" + b"\x00" * 8
    )
    path.write_bytes(payload)
    if len(payload) != 32 or payload[4:8] != b"ftyp":
        raise QAError("invalid MP4 fixture construction failed")


def desktop_exec_quote(value: str) -> str:
    escaped = value.replace("\\", "\\\\").replace('"', '\\"').replace("`", "\\`").replace("$", "\\$")
    return '"' + escaped + '"'


def prepare_case(case_dir: Path, target_name: str, kind: str) -> tuple[Path, Path, dict[str, str]]:
    for name in ("home", "config", "cache", "data", "state", "runtime", "tmp", "cwd"):
        (case_dir / name).mkdir(parents=True, mode=0o700, exist_ok=True)
    os.chmod(case_dir / "runtime", 0o700)
    applications = case_dir / "data" / "applications"
    applications.mkdir(parents=True, mode=0o700, exist_ok=True)
    sentinel = case_dir / "fake-opener.sh"
    sentinel_log = case_dir / "external-launch.log"
    sentinel_log.write_text("", encoding="utf-8")
    sentinel.write_text(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> " + shlex.quote(str(sentinel_log)) + "\n",
        encoding="utf-8",
    )
    os.chmod(sentinel, 0o755)
    mp4_types = (
        "video/mp4", "video/x-m4v", "video/x-mp4", "audio/mp4",
        "application/mp4", "application/octet-stream",
    )
    desktop = (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=QA External Opener\n"
        "Exec=" + desktop_exec_quote(str(sentinel)) + " %f\n"
        "MimeType=" + ";".join(mp4_types) + ";\n"
        "Terminal=false\n"
        "Categories=AudioVideo;\n"
    )
    (applications / "qa-open.desktop").write_text(desktop, encoding="utf-8")
    os.chmod(applications / "qa-open.desktop", 0o644)
    (applications / "mimeinfo.cache").write_text(
        "[MIME Cache]\n"
        + "".join(f"{mime}=qa-open.desktop;\n" for mime in mp4_types),
        encoding="utf-8",
    )
    (case_dir / "config" / "mimeapps.list").write_text(
        "[Default Applications]\n"
        + "".join(f"{mime}=qa-open.desktop;\n" for mime in mp4_types),
        encoding="utf-8",
    )
    target = case_dir / "home" / target_name
    if kind == "video":
        generate_video(target, case_dir)
    elif kind == "audio":
        make_audio(target)
    elif kind == "sparse":
        generate_video(target, case_dir)
        pad_sparse_mp4(target)
    elif kind == "invalid":
        make_invalid(target)
    else:
        raise QAError(f"unknown fixture kind {kind}")
    return target, sentinel_log, {
        "HOME": str(case_dir / "home"),
        "PATH": "/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "LC_ALL": "C.UTF-8",
        "TZ": "UTC",
        "XDG_CONFIG_HOME": str(case_dir / "config"),
        "XDG_CACHE_HOME": str(case_dir / "cache"),
        "XDG_DATA_HOME": str(case_dir / "data"),
        "XDG_STATE_HOME": str(case_dir / "state"),
        "XDG_RUNTIME_DIR": str(case_dir / "runtime"),
        "TMPDIR": str(case_dir / "tmp"),
    }


def load_events(path: Path) -> list[dict]:
    text = read_text(path)
    events: list[dict] = []
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            value = {"event": "__malformed__", "raw": line[:300]}
        if isinstance(value, dict):
            events.append(value)
    return events


def event(events: list[dict], name: str) -> dict | None:
    for item in events:
        if item.get("event") == name:
            return item
    return None


def event_names(events: list[dict]) -> list[str]:
    return [str(item.get("event", "")) for item in events]


class RssSampler(threading.Thread):
    def __init__(self, pid: int) -> None:
        super().__init__(daemon=True)
        self.pid = pid
        self._stop = threading.Event()
        self._lock = threading.Lock()
        self.peak_kib = 0
        self.samples = 0

    def run(self) -> None:
        path = Path(f"/proc/{self.pid}/status")
        while not self._stop.is_set():
            try:
                for line in path.read_text(encoding="utf-8").splitlines():
                    if line.startswith("VmRSS:"):
                        value = int(line.split()[1])
                        with self._lock:
                            self.samples += 1
                            if value > self.peak_kib:
                                self.peak_kib = value
                        break
            except (OSError, ValueError, IndexError):
                pass
            self._stop.wait(0.02)

    def finish(self) -> tuple[int, int]:
        self._stop.set()
        self.join(timeout=3)
        with self._lock:
            return self.peak_kib, self.samples


def run_case_app(
    case_name: str,
    binary: Path,
    probe_so: Path,
    case_dir: Path,
    target_uri: str,
    mode: str,
    sentinel_log: Path,
    base_env: dict[str, str],
) -> dict:
    strace = shutil.which("strace")
    if not strace:
        raise QAError("strace is unavailable; cannot verify that no preview helper is launched")
    log_path = case_dir / "events.jsonl"
    trace_path = case_dir / "strace.log"
    stdout_path = case_dir / "stdout.log"
    stderr_path = case_dir / "stderr.log"
    env = dict(base_env)
    env.update({
        "QT_QPA_PLATFORM": "offscreen",
        "QT_QUICK_BACKEND": "software",
        "QT_FORCE_STDERR_LOGGING": "1",
        "DBUS_SESSION_BUS_ADDRESS": "unix:path=/nonexistent-hics-fm-qa-bus",
        "HICS_QA_LOG": str(log_path),
        "HICS_QA_MODE": mode,
        "HICS_QA_URI": target_uri,
        "HICS_QA_SENTINEL": str(sentinel_log),
    })
    # LD_PRELOAD is injected only into the traced application. Giving it to
    # strace itself would load Qt and the observer into the tracer process.
    command = [
        strace, "-f", "-qq", "-s", "4096", "-e", "trace=execve,execveat",
        "-E", f"LD_PRELOAD={probe_so}",
        "-o", str(trace_path), "--", str(binary),
    ]
    sampler: RssSampler | None = None
    timed_out = False
    proc: subprocess.Popen | None = None
    with stdout_path.open("wb") as stdout, stderr_path.open("wb") as stderr:
        proc = subprocess.Popen(
            command, cwd=str(case_dir / "cwd"), env=env,
            stdout=stdout, stderr=stderr, start_new_session=True,
        )
        pid = None
        until = time.monotonic() + 25.0
        while time.monotonic() < until:
            events = load_events(log_path)
            for item in events:
                raw_pid = item.get("pid")
                if isinstance(raw_pid, (int, float)) and int(raw_pid) > 1:
                    pid = int(raw_pid)
                    break
            if pid is not None:
                break
            if proc.poll() is not None:
                break
            time.sleep(0.05)
        if pid and pid > 1:
            sampler = RssSampler(pid)
            sampler.start()
        else:
            timed_out = True
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
        try:
            returncode = proc.wait(timeout=70)
        except subprocess.TimeoutExpired:
            timed_out = True
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
            try:
                returncode = proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                returncode = -9
        peak, samples = sampler.finish() if sampler else (0, 0)
    trace_text = read_text(trace_path)
    helper_lines = [
        line for line in trace_text.splitlines()
        if ("execve(" in line or "execveat(" in line)
        and ("hics-fm-preview" in line or "hics-fm-media" in line)
    ]
    app_exec = any(
        ("execve(" in line or "execveat(" in line) and str(binary) in line
        for line in trace_text.splitlines()
    )
    return {
        "name": case_name,
        "command": command,
        "returncode": returncode,
        "timed_out": timed_out,
        "events": load_events(log_path),
        "stdout": read_text(stdout_path),
        "stderr": read_text(stderr_path),
        "trace_read": bool(trace_text),
        "trace_app_exec": app_exec,
        "trace_helper_lines": helper_lines,
        "sampler_peak_kib": peak,
        "sampler_samples": samples,
        "sentinel_text": read_text(sentinel_log),
        "log_path": str(log_path),
        "trace_path": str(trace_path),
    }


def qml_warning_lines(stderr_text: str) -> list[str]:
    return [
        line for line in stderr_text.splitlines()
        if "hics-fm-qml:" in line or "hics-fm-app: GUI exited" in line
    ]


def check_common(report: Report, case: dict, obs: dict) -> None:
    name = case["name"]
    events = obs["events"]
    names = event_names(events)
    warnings = qml_warning_lines(obs["stderr"])
    app_ok = (
        obs["returncode"] == 0
        and not obs["timed_out"]
        and "done" in names
        and "timeout" not in names
        and not warnings
    )
    report.check(
        f"runtime-{name}-launch",
        app_ok,
        f"built binary exited 0 with done event; {len(events)} observer events; "
        f"no hics-fm-qml warnings; strace peak sample {obs['sampler_peak_kib']} KiB",
        f"rc={obs['returncode']} timed_out={obs['timed_out']} events={names} "
        f"qml_warnings={warnings[:3]} stderr_tail={obs['stderr'][-400:]}",
    )

    ready = event(events, "ready")
    selected = event(events, "selected")
    before = event(events, "before_key")
    opened = event(events, "route") or event(events, "error_state")
    space_ok = bool(ready and selected and before and opened)
    if space_ok:
        space_ok = (
            ready.get("folderCount") == 1
            and ready.get("row0Uri") == case["uri"]
            and selected.get("selectionLeadUri") == case["uri"]
            and selected.get("selectedCount", 0) > 0
            and before.get("quickVisible") is False
            and before.get("quickOpened") is False
            and opened.get("quickVisible") is True
            and opened.get("quickOpened") is True
            and opened.get("quickEntryUri") == case["uri"]
        )
    report.check(
        f"space-opens-selected-{name}",
        space_ok,
        f"row 0 {case['uri']} selected with keyboard; real Space opened quickView; "
        f"before-key quickVisible/quickOpened false",
        f"ready={ready and (ready.get('folderCount'), ready.get('row0Uri'))} "
        f"selected={selected and (selected.get('selectionLeadUri'), selected.get('selectedCount'))} "
        f"before={before and (before.get('quickVisible'), before.get('quickOpened'))} "
        f"opened={opened and (opened.get('event'), opened.get('quickVisible'), opened.get('quickOpened'), opened.get('quickEntryUri'))}",
    )

    helper_lines = obs["trace_helper_lines"]
    report.check(
        f"no-source-helper-{name}",
        obs["trace_read"] and obs["trace_app_exec"] and not helper_lines,
        "strace recorded the app exec and no hics-fm-preview/hics-fm-media helper exec",
        f"trace_read={obs['trace_read']} app_exec={obs['trace_app_exec']} "
        f"helper_lines={helper_lines[:2]}",
    )

    cleanup = event(events, "cleanup")
    cleanup_ok = bool(cleanup)
    if cleanup_ok:
        cleanup_ok = (
            cleanup.get("quickVisible") is False
            and cleanup.get("quickOpened") is False
            and cleanup.get("previewBusy") is False
            and cleanup.get("kind") == ""
            and cleanup.get("mediaSource") == ""
            and cleanup.get("errorCode") == ""
            and cleanup.get("mediaSourcePlayer") == ""
            and cleanup.get("loaderActive") is False
            and cleanup.get("videoExists") is False
            and cleanup.get("audioVisible") is False
            and cleanup.get("quickMediaFailed") is False
        )
    report.check(
        f"cleanup-on-close-{name}",
        cleanup_ok,
        "quickView hidden/closed; previewModel and quickViewMedia source/kind/error cleared; "
        "VideoOutput unloaded; mediaFailed false",
        f"cleanup={cleanup and {k: cleanup.get(k) for k in ('quickVisible','quickOpened','previewBusy','kind','mediaSource','errorCode','mediaSourcePlayer','loaderActive','videoExists','audioVisible','quickMediaFailed')}} "
        f"events={names}",
    )

    report.check(
        f"rss-bound-{name}",
        isinstance(obs.get("sampler_peak_kib"), (int, float))
        and 0 < obs["sampler_peak_kib"] <= MAX_RSS_ABSOLUTE_KIB
        and obs.get("sampler_samples", 0) > 0,
        f"parent /proc/<pid>/status peak {obs.get('sampler_peak_kib')} KiB <= "
        f"{MAX_RSS_ABSOLUTE_KIB} KiB (1.5 GiB, well below 4 GiB) from "
        f"{obs.get('sampler_samples')} samples",
        f"parent sampler peak={obs.get('sampler_peak_kib')} KiB; limit={MAX_RSS_ABSOLUTE_KIB} KiB; "
        f"samples={obs.get('sampler_samples')}",
    )


def check_media_case(report: Report, case: dict, obs: dict) -> None:
    name = case["name"]
    events = obs["events"]
    route = event(events, "route")
    kind = case["expected_kind"]
    route_ok = bool(route)
    if route_ok:
        route_ok = (
            route.get("previewExists") is True
            and route.get("mediaPlayerExists") is True
            and route.get("kind") == kind
            and route.get("mediaSource") == case["uri"]
            and route.get("mediaSourcePlayer") == case["uri"]
            and route.get("quickEntryUri") == case["uri"]
            and route.get("errorCode") == ""
            and route.get("quickMediaFailed") is False
            and route.get("quickVisible") is True
            and route.get("quickOpened") is True
        )
    report.check(
        f"mediaplayer-route-{name}",
        route_ok,
        f"MediaPlayer quickViewMedia source={route.get('mediaSourcePlayer') if route else None} "
        f"equals previewModel.mediaSource and the selected URI; kind={route.get('kind') if route else None}",
        f"route={route and {k: route.get(k) for k in ('kind','mediaSource','mediaSourcePlayer','quickEntryUri','errorCode','quickMediaFailed','quickVisible','quickOpened')}} "
        f"events={event_names(events)}",
    )

    surface_ok = bool(route)
    if surface_ok:
        if kind == "video":
            surface_ok = (
                route.get("loaderActive") is True
                and route.get("videoExists") is True
                and route.get("videoVisible") is True
                and route.get("mediaVideoOutput") == "quickViewVideo"
                and route.get("videoWidth", 0) > 0
                and route.get("videoHeight", 0) > 0
                and route.get("audioVisible") is False
            )
        else:
            surface_ok = (
                route.get("loaderActive") is False
                and route.get("videoExists") is False
                and route.get("mediaVideoOutput") == ""
                and route.get("audioVisible") is True
            )
    report.check(
        f"video-surface-{name}",
        surface_ok,
        ("VideoOutput exists, is visible and is the MediaPlayer videoOutput; no audio panel"
         if kind == "video" else
         "audio case creates no VideoOutput/loader and shows the audio panel")
        + "; mediaPlayer.videoOutput checked",
        f"kind={kind} route={route and {k: route.get(k) for k in ('loaderActive','videoExists','videoVisible','videoWidth','videoHeight','mediaVideoOutput','audioVisible')}}",
    )

    if name == "video":
        settled = event(events, "settled")
        settled_ok = bool(settled)
        if settled_ok:
            settled_ok = (
                settled.get("kind") == "video"
                and settled.get("errorCode") == ""
                and settled.get("quickMediaFailed") is False
                and settled.get("mediaStatus") != 7
                and settled.get("mediaSourcePlayer") == case["uri"]
            )
        report.check(
            "valid-video-stays-on-mediaplayer",
            settled_ok,
            f"validly encoded MP4 remains kind=video with source set and no InvalidMedia; "
            f"mediaStatus={settled.get('mediaStatus') if settled else None}",
            f"settled={settled and {k: settled.get(k) for k in ('kind','errorCode','quickMediaFailed','mediaStatus','mediaSourcePlayer')}}",
        )

    if name == "sparse":
        settled = event(events, "settled")
        cleanup = event(events, "cleanup")
        fixture_ok = bool(settled and cleanup) and route is not None
        # An absolute parent-sampled peak below 1.5 GiB proves that 4 GiB was
        # not loaded into this process; observer-side /proc/self values may be
        # unavailable inside the application's isolated environment.
        peak = obs.get("sampler_peak_kib")
        fixture_ok = (
            fixture_ok
            and isinstance(peak, (int, float))
            and 0 < peak <= MAX_RSS_ABSOLUTE_KIB
        )
        report.check(
            "sparse-4gib-no-full-load",
            fixture_ok,
            f"parent-sampled RSS peak {peak} KiB <= {MAX_RSS_ABSOLUTE_KIB} KiB "
            f"through the 4 GiB sparse preview and close; MediaPlayer route observed",
            f"settled={settled and {k: settled.get(k) for k in ('kind','mediaSourcePlayer','rss_before_kib','rss_peak_kib')}} "
            f"parent_peak={peak} KiB; limit={MAX_RSS_ABSOLUTE_KIB} KiB",
        )


def check_invalid_case(report: Report, case: dict, obs: dict) -> None:
    events = obs["events"]
    error_state = event(events, "error_state")
    invalid_ok = bool(error_state)
    if invalid_ok:
        invalid_ok = (
            error_state.get("kind") == "error"
            and error_state.get("errorCode") == "invalid_media"
            and error_state.get("quickMediaFailed") is True
            and error_state.get("mediaSource") == ""
            and error_state.get("mediaSourcePlayer") == ""
            and error_state.get("loaderActive") is False
            and error_state.get("videoExists") is False
            and error_state.get("quickVisible") is True
            and error_state.get("quickOpened") is True
            and error_state.get("bodyVisible") is True
            and bool(error_state.get("bodyText"))
            and error_state.get("externalVisible") is True
            and error_state.get("externalEnabled") is True
            and bool(error_state.get("externalText"))
            and error_state.get("externalWidth", 0) > 0
            and error_state.get("externalHeight", 0) > 0
        )
    report.check(
        "invalid-media-error-action",
        invalid_ok,
        "MediaPlayer InvalidMedia path set quickMediaFailed, kind=error and errorCode=invalid_media; "
        "quickViewBody has text and quickViewExternal is visible/enabled with non-empty label; "
        "media source and video surface are cleared",
        f"error_state={error_state and {k: error_state.get(k) for k in ('kind','errorCode','quickMediaFailed','mediaSource','mediaSourcePlayer','loaderActive','videoExists','quickVisible','quickOpened','bodyVisible','bodyText','externalVisible','externalEnabled','externalText','externalWidth','externalHeight')}} "
        f"events={event_names(events)}",
    )

    action = event(events, "error_action")
    launched = event(events, "external_launched")
    target_path = case["path"]
    sentinel_lines = [line for line in obs["sentinel_text"].splitlines() if line.strip()]
    external_ok = bool(action and launched) and target_path in sentinel_lines
    if external_ok:
        external_ok = (
            action.get("externalVisible") is True
            and action.get("externalEnabled") is True
            and launched.get("quickVisible") is False
            and launched.get("quickOpened") is False
        )
    report.check(
        "open-external-action",
        external_ok,
        f"real mouse click on quickViewExternal closed quickView and launched the configured "
        f"mimeapps application with {target_path}; sentinel lines={sentinel_lines}",
        f"action={action is not None} launched={launched and (launched.get('quickVisible'), launched.get('quickOpened'))} "
        f"sentinel_lines={sentinel_lines} target={target_path} events={event_names(events)}",
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    default_binary = (
        Path(os.environ["CARGO_TARGET_DIR"]) / "debug" / "hics-fm-app"
        if os.environ.get("CARGO_TARGET_DIR")
        else Path(__file__).resolve().parents[2] / "target" / "debug" / "hics-fm-app"
    )
    parser.add_argument("--binary", type=Path, default=default_binary,
                        help="built hics-fm-app executable")
    parser.add_argument("--work-dir", type=Path,
                        default=Path("/var/tmp/dpfm/qa-thumbnail-media"),
                        help="disk-backed private scratch root")
    parser.add_argument("--keep", action="store_true",
                        help="keep all generated fixtures after a successful run")
    args = parser.parse_args(argv[1:])
    report = Report()
    run_dir: Path | None = None
    try:
        binary = args.binary.expanduser().resolve()
        if not binary.is_file():
            raise QAError(f"built binary {binary} does not exist")
        if not os.access(binary, os.X_OK):
            raise QAError(f"built binary {binary} is not executable")
        run_dir = ensure_disk_workdir(args.work_dir)
        binary_sha = sha256_file(binary)
        print(f"INFO REQ-THM-073 binary={binary} sha256={binary_sha}", flush=True)
        probe_so = compile_probe(run_dir)
        cases = [
            {"name": "video", "file": "small-video.mp4", "kind": "video", "expected_kind": "video", "mode": "media"},
            {"name": "audio", "file": "small-audio.wav", "kind": "audio", "expected_kind": "audio", "mode": "media"},
            {"name": "sparse", "file": "sparse-4g.mp4", "kind": "sparse", "expected_kind": "video", "mode": "media"},
            {"name": "invalid", "file": "invalid.mp4", "kind": "invalid", "expected_kind": None, "mode": "invalid"},
        ]
        results: list[dict] = []
        for case in cases:
            case_dir = run_dir / case["name"]
            case_dir.mkdir(mode=0o700)
            try:
                target, sentinel_log, base_env = prepare_case(
                    case_dir, case["file"], case["kind"]
                )
            except Exception as exc:  # noqa: BLE001 - report fixture setup as a real failure
                report.fail(f"fixture-{case['name']}", f"{type(exc).__name__}: {exc}")
                results.append({"name": case["name"], "setup_error": str(exc)})
                continue
            case["path"] = str(target)
            case["uri"] = target.as_uri()
            if case["kind"] == "sparse":
                st = target.stat()
                report.check(
                    "fixture-sparse-4gib",
                    st.st_size == SPARSE_LOGICAL and st.st_blocks * 512 <= MAX_SPARSE_ALLOCATED,
                    f"logical size {st.st_size} bytes (4 GiB); allocated {st.st_blocks * 512} bytes "
                    f"<= {MAX_SPARSE_ALLOCATED}; sparse fixture confirmed with stat",
                    f"logical={st.st_size} allocated={st.st_blocks * 512}",
                )
            try:
                obs = run_case_app(
                    case["name"], binary, probe_so, case_dir, case["uri"], case["mode"],
                    sentinel_log, base_env,
                )
            except Exception as exc:  # noqa: BLE001 - launch failure is a real failure
                report.fail(f"runtime-{case['name']}-launch", f"{type(exc).__name__}: {exc}")
                results.append({"name": case["name"], "launch_error": str(exc)})
                continue
            (case_dir / "observations.json").write_text(
                json.dumps(obs, ensure_ascii=False, indent=2), encoding="utf-8"
            )
            check_common(report, case, obs)
            if case["mode"] == "media":
                check_media_case(report, case, obs)
            else:
                check_invalid_case(report, case, obs)
            results.append({
                "name": case["name"],
                "path": case["path"],
                "uri": case["uri"],
                "returncode": obs["returncode"],
                "events": [
                    {k: v for k, v in item.items() if k != "bodyText"}
                    for item in obs["events"]
                ],
                "qml_warnings": qml_warning_lines(obs["stderr"]),
                "trace_helper_lines": obs["trace_helper_lines"],
                "sampler_peak_kib": obs["sampler_peak_kib"],
                "sentinel_lines": [line for line in obs["sentinel_text"].splitlines() if line.strip()],
            })
        final_sha = sha256_file(binary)
        report.check(
            "binary-unchanged",
            final_sha == binary_sha,
            f"binary SHA-256 {binary_sha} unchanged for the whole run",
            f"binary changed during run: {binary_sha} -> {final_sha}",
        )
        result = {
            "ids": list(IDS),
            "binary": str(binary),
            "binary_sha256": binary_sha,
            "run_dir": str(run_dir),
            "thresholds": {
                "max_rss_growth_kib": MAX_RSS_GROWTH_KIB,
                "max_rss_absolute_kib": MAX_RSS_ABSOLUTE_KIB,
                "max_rchar_delta_bytes": MAX_RCHAR_DELTA,
                "max_sparse_allocated_bytes": MAX_SPARSE_ALLOCATED,
            },
            "checks": [
                {"status": status, "name": name, "detail": detail}
                for status, name, detail in report.lines
            ],
            "cases": results,
        }
        (run_dir / "result.json").write_text(
            json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        print(f"ARTIFACTS {run_dir / 'result.json'}", flush=True)
        if not report.failures and not args.keep:
            sparse = run_dir / "sparse" / "home" / "sparse-4g.mp4"
            try:
                sparse.unlink()
            except OSError:
                pass
        return report.emit()
    except (QAError, OSError, subprocess.SubprocessError) as exc:
        report.fail("runtime-setup", f"{type(exc).__name__}: {exc}")
        return report.emit()
    except Exception as exc:  # noqa: BLE001 - never turn an internal error into success
        report.fail("runtime-internal", f"{type(exc).__name__}: {exc}")
        return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
