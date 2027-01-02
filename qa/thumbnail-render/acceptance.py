#!/usr/bin/env python3
"""Independent measurement probe for thumbnail/preview latency and model batches.

The probe is an external shared library loaded into the real product binary.  It
does not import or patch the product.  Fixtures use two independent colours: the
source PNG is red, while every valid TMS thumbnail is lime.  A rendered pixel is
therefore an oracle for which data reached the screen, separately from the
QML ``status``/model fields.

Measured requirements:
  REQ-THM-071  Space to first preview image frame for a cached file <= 60 ms.
  REQ-THM-093  Grid scroll frame p99 <= 16.7 ms with >= 100 visible ready images.
  REQ-THM-029  Model notification count, batched at most once per frame.

Usage:
  python3 -B qa/thumbnail-render/acceptance.py --binary PATH [--mode all]
      [--work DIR] [--artifacts DIR] [--width 1600] [--height 1200]
      [--files 600] [--space-attempts 5] [--grid-target-frames 600]
  python3 -B qa/thumbnail-render/acceptance.py --self-test [--work DIR]

``--self-test`` (alias ``--negative-controls``) runs only the cached-preview
and model-notification oracle negative controls.  A synthetic cached-preview
report at exactly 60 ms must be accepted, while a 61 ms open, a just-over-60 ms
open, a cached-source mismatch, blank first/settled frames (including a blank
first frame alongside a valid settled frame) and a decoded red pixel must each
be rejected.  Every saved first or settled frame screenshot is checked
independently, so a valid settled frame cannot mask a contradicted first frame.
The first frame accepts cached green (green dominant over red and blue, e.g.
popup fade opacity [15, 164, 13]), while the settled frame requires strict
cached lime.  The REQ-THM-029 controls route a synthetic grid trace through
``check_grid``: a trace with one candidate thumbnail notification per frame is
accepted, while a frame with more than one thumbnail notification, ready events
with no notification, and notification counts backed only by non-candidate model
signal names are rejected.  The controls do not require a product binary and do
not weaken the measured criteria.  The normal ``--mode space`` output keeps
exactly its three REQ-THM-071 rows; the negative controls are opt-in so that
acceptance stages which count those rows are unaffected.

The probe is built from the embedded source into the disk-backed work directory.
No application build is performed here; the lead supplies the built binary.
Exit 0 only when every runtime condition measured by this script passes.
Exit 1 on a failed or incomplete measurement.  Exit 2 on invalid arguments.

REQ-THM-071 is accepted only from the configured number of measured opens
including the first opening after launch, whose latencies begin at the captured
Space key press and end on an Image.Ready frame whose source equals
cachedPreview.imageSource.  Missing, non-finite or negative latencies,
incomplete attempt traces and a cached-color claim not confirmed by every saved
first/settled frame screenshot at the sampled coordinates (first as cached
green, settled as strict cached lime) make the measurement invalid instead of
passing by default.
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image
from PIL.PngImagePlugin import PngInfo


ROOT = Path(__file__).resolve().parents[2]

CANDIDATE_SIGNALS = {
    "dataChanged",
    "rowsInserted",
    "rowsRemoved",
    "rowsMoved",
    "modelReset",
    "layoutChanged",
}


def is_candidate_model_signal(name: str) -> bool:
    """Mirror the probe's isCandidateSignal predicate on reported names."""
    return "thumb" in name.lower() or name in CANDIDATE_SIGNALS

PROBE_SOURCE = r'''// External observer for cached preview latency, grid frames and model signals.
#include <QAbstractItemModel>
#include <QColor>
#include <QCoreApplication>
#include <QEvent>
#include <QHash>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeyEvent>
#include <QList>
#include <QMetaMethod>
#include <QMetaObject>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSet>
#include <QString>
#include <QTest>
#include <QSignalSpy>
#include <QTimer>
#include <QVector>
#include <climits>
#include <cmath>
#include <ctime>
#include <cstdio>

namespace {
qint64 monoNs() {
    timespec t{};
    clock_gettime(CLOCK_MONOTONIC, &t);
    return static_cast<qint64>(t.tv_sec) * 1000000000LL + t.tv_nsec;
}

int envInt(const char *name, int fallback) {
    bool ok = false;
    const int value = qEnvironmentVariableIntValue(name, &ok);
    return ok ? value : fallback;
}

QJsonArray rgbJson(const QColor &color) {
    QJsonArray rgb;
    if (color.isValid()) {
        rgb.append(color.red());
        rgb.append(color.green());
        rgb.append(color.blue());
    }
    return rgb;
}

QString colorName(const QColor &color) {
    if (!color.isValid()) return QStringLiteral("invalid");
    if (color.red() <= 60 && color.green() >= 200 && color.blue() <= 60)
        return QStringLiteral("cached-lime");
    if (color.red() >= 200 && color.green() <= 60 && color.blue() <= 60)
        return QStringLiteral("source-red");
    return QStringLiteral("other");
}

bool isCachedImage(const QColor &color) {
    return color.isValid() && color.green() >= 60
        && color.green() > color.red() + 30 && color.green() > color.blue() + 30;
}
bool isLime(const QColor &color) {
    return color.isValid() && color.red() <= 60 && color.green() >= 200
        && color.blue() <= 60;
}

bool isRed(const QColor &color) {
    return color.isValid() && color.red() >= 200 && color.green() <= 60
        && color.blue() <= 60;
}

bool isCandidateSignal(const QString &name) {
    if (name.contains(QStringLiteral("thumb"), Qt::CaseInsensitive)) return true;
    return name == QStringLiteral("dataChanged")
        || name == QStringLiteral("rowsInserted")
        || name == QStringLiteral("rowsRemoved")
        || name == QStringLiteral("rowsMoved")
        || name == QStringLiteral("modelReset")
        || name == QStringLiteral("layoutChanged");
}

QQuickItem *visibleItem(QQuickWindow *window, const QString &name) {
    for (auto *item : window->findChildren<QQuickItem *>(name)) {
        if (item->isVisible() && item->width() > 0 && item->height() > 0)
            return item;
    }
    return nullptr;
}

struct SamplePoint {
    QColor color;
    int x = -1;
    int y = -1;
};

SamplePoint sampleItemPoint(QImage &shot, QQuickItem *item) {
    SamplePoint sample;
    if (shot.isNull() || !item || item->width() <= 0 || item->height() <= 0)
        return sample;
    const QPointF scene = item->mapToScene(
        QPointF(item->width() / 2.0, item->height() / 2.0));
    const qreal dpr = shot.devicePixelRatio() > 0 ? shot.devicePixelRatio() : 1.0;
    const int x = qRound(scene.x() * dpr);
    const int y = qRound(scene.y() * dpr);
    if (x < 0 || y < 0 || x >= shot.width() || y >= shot.height())
        return sample;
    sample.x = x;
    sample.y = y;
    sample.color = shot.pixelColor(x, y);
    return sample;
}

QColor sampleItem(QImage &shot, QQuickItem *item) {
    return sampleItemPoint(shot, item).color;
}

struct GridStats {
    int visible = 0;
    int ready = 0;
    QList<QQuickItem *> readyImages;
};

class Observer final : public QObject {
    QString mode;
    int rows = 0;
    int windowWidth = 1600;
    int windowHeight = 1200;
    QPointer<QQuickWindow> window;
    bool finished = false;
    bool timedOut = false;
    QString error;
    qint64 constructedAt = 0;
    qint64 lastHandledFrame = 0;
    int totalFrames = 0;

    // Space / QuickView state.
    enum SpaceState { SWaitView, SArm, SWaitOpen, SColor, SWaitClose };
    SpaceState spaceState = SWaitView;
    QPointer<QQuickItem> ownerView;
    QPointer<QQuickItem> spaceViewport;
    QPointer<QObject> folderModel;
    bool clickSent = false;
    int clickFrames = 0;
    QString selectionMethod = QStringLiteral("none");
    bool focusForced = false;
    qint64 spaceKeyAt = 0;
    bool keyCaptured = false;
    qint64 firstAttemptFrameAt = 0;
    qint64 colorWaitAt = 0;
    int measuredAttempts = 0;
    int targetAttempts = 5;
    QJsonArray attempts;
    QJsonObject pendingAttempt;
    QString closeMethod = QStringLiteral("space");
    int closeFrames = 0;
    int closedFrames = 0;
    int openTimeoutMs = 3000;

    // Grid / notification state.
    bool resized = false;
    bool switched = false;
    int switchTries = 0;
    int switchFrames = 0;
    bool switchFocusForced = false;
    QPointer<QQuickItem> gridView;
    bool modelAttached = false;
    bool measuring = false;
    bool colorChecked = false;
    int colorAttempts = 0;
    int targetFrames = 600;
    int movePx = 8;
    QVector<qint64> intervalsUs;
    QVector<int> visibleArr;
    QVector<int> readyArr;
    QVector<int> newReadyArr;
    QVector<int> modelCandidateArr;
    QVector<int> modelAllArr;
    QVector<bool> qualifiedArr;
    QVector<bool> movedArr;
    int pendingAll = 0;
    int pendingCandidate = 0;
    QHash<QString, int> signalNames;
    struct SignalSpy { QString name; QSignalSpy *spy; int seen; };
    QVector<SignalSpy> signalSpies;
    QSet<QObject *> readySeen;
    int readyEvents = 0;
    int qualifiedFrames = 0;
    qint64 lastFrameAt = 0;
    qint64 scrollY = 0;
    int scrollDir = 1;
    int pauseFrames = 0;
    int unqualifiedRun = 0;
    bool prevQualified = false;
    bool movedSinceLastFrame = false;
    QJsonObject colorCheck;
    QString gridShotPath;
    int visibleMin = INT_MAX;
    int readyMin = INT_MAX;

public:
    explicit Observer(QObject *app) : QObject(app) {
        constructedAt = monoNs();
        mode = qEnvironmentVariable("THM_PROBE_MODE", QStringLiteral("space"));
        rows = envInt("THM_ROWS", 1);
        windowWidth = envInt("THM_WIDTH", 1600);
        windowHeight = envInt("THM_HEIGHT", 1200);
        targetAttempts = envInt("THM_SPACE_ATTEMPTS", 5);
        targetFrames = envInt("THM_GRID_TARGET_FRAMES", 600);
        movePx = envInt("THM_GRID_MOVE_PX", 8);
        openTimeoutMs = envInt("THM_OPEN_TIMEOUT_MS", 3000);
        gridShotPath = qEnvironmentVariable("THM_GRID_SHOT");
        bool ok = false;
        qint64 timeoutMs = qEnvironmentVariable("THM_TIMEOUT_MS").toLongLong(&ok);
        if (!ok) timeoutMs = mode == QStringLiteral("grid") ? 60000 : 30000;
        QTimer::singleShot(static_cast<int>(timeoutMs), this, [this] { timeoutHit(); });
        app->installEventFilter(this);
    }

private:
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (!window && event->type() == QEvent::Show) {
            if (auto *shown = qobject_cast<QQuickWindow *>(obj)) {
                window = shown;
                connect(shown, &QQuickWindow::frameSwapped, this, [this] {
                    const qint64 t = monoNs();
                    QMetaObject::invokeMethod(this, [this, t] {
                        if (finished || !window || t <= lastHandledFrame) return;
                        lastHandledFrame = t;
                        frame(t);
                    }, Qt::QueuedConnection);
                }, Qt::DirectConnection);
            }
        }
        if (mode == QStringLiteral("space") && spaceState == SArm
            && event->type() == QEvent::KeyPress) {
            auto *key = static_cast<QKeyEvent *>(event);
            if (key->key() == Qt::Key_Space && !key->isAutoRepeat()) {
                spaceKeyAt = monoNs();
                keyCaptured = true;
                spaceState = SWaitOpen;
            }
        }
        return false;
    }

    void frame(qint64 t) {
        if (!window) return;
        ++totalFrames;
        if (mode == QStringLiteral("grid")) frameGrid(t);
        else frameSpace(t);
    }

    QQuickItem *ensureOwner() {
        if (!ownerView) ownerView = window->findChild<QQuickItem *>("folderView");
        if (!folderModel) folderModel = window->findChild<QObject *>("folderModel");
        return ownerView;
    }

    QList<QQuickItem *> visibleDelegates(QQuickItem *viewport) {
        QList<QQuickItem *> out;
        auto *content = viewport->property("contentItem").value<QQuickItem *>();
        if (!content) return out;
        for (auto *child : content->childItems()) {
            bool ok = false;
            const int index = child->property("index").toInt(&ok);
            if (!ok || index < 0 || !child->isVisible()) continue;
            if (child->y() + child->height() <= -content->y()
                || child->y() >= -content->y() + viewport->height()) continue;
            out.append(child);
        }
        return out;
    }

    void frameSpace(qint64 t) {
        auto *owner = ensureOwner();
        if (!owner || !folderModel) {
            window->update();
            return;
        }
        if (!spaceViewport) {
            spaceViewport = visibleItem(window, QStringLiteral("listViewport"));
            if (!spaceViewport) spaceViewport = visibleItem(window, QStringLiteral("gridViewport"));
        }
        if (!spaceViewport) {
            window->update();
            return;
        }
        if (spaceViewport->property("count").toInt() != rows
            || folderModel->property("busy").toBool()
            || !window->isActive()) {
            window->update();
            return;
        }
        if (spaceState == SWaitView) {
            if (!clickSent) {
                const auto delegates = visibleDelegates(spaceViewport);
                QQuickItem *first = nullptr;
                for (auto *delegate : delegates) {
                    bool ok = false;
                    if (delegate->property("index").toInt(&ok) == 0 && ok) {
                        first = delegate;
                        break;
                    }
                }
                if (!first) {
                    window->update();
                    return;
                }
                const QPointF point = first->mapToScene(
                    QPointF(first->width() / 2.0, first->height() / 2.0));
                QTest::mouseClick(window.data(), Qt::LeftButton, Qt::NoModifier,
                                  point.toPoint());
                clickSent = true;
                clickFrames = 0;
                window->update();
                return;
            }
            if (owner->property("currentIndex").toInt() != 0) {
                ++clickFrames;
                if (clickFrames > 30) {
                    if (auto *model = qobject_cast<QAbstractItemModel *>(folderModel.data())) {
                        QMetaObject::invokeMethod(model, "selectRow",
                                                  Q_ARG(int, 0), Q_ARG(int, 0));
                    }
                    owner->setProperty("currentIndex", 0);
                    owner->forceActiveFocus();
                    selectionMethod = QStringLiteral("model-fallback");
                    focusForced = true;
                    clickFrames = 0;
                }
                window->update();
                return;
            }
            if (selectionMethod == QStringLiteral("none"))
                selectionMethod = QStringLiteral("mouse");
            if (!owner->hasActiveFocus()) {
                owner->forceActiveFocus();
                focusForced = true;
            }
            spaceState = SArm;
            keyCaptured = false;
            spaceKeyAt = 0;
            // Fallback only: measure from before the synthetic click, never from
            // after it, so an uncaptured key cannot shorten the latency.
            const qint64 beforeClick = monoNs();
            QTest::keyClick(window.data(), Qt::Key_Space);
            if (spaceState == SArm) {
                spaceKeyAt = beforeClick;
                spaceState = SWaitOpen;
            }
            window->update();
            return;
        }

        if (spaceState == SWaitOpen || spaceState == SColor) {
            QObject *quick = window->findChild<QObject *>("quickView");
            QQuickItem *image = window->findChild<QQuickItem *>("quickViewImage");
            QObject *cachedPreview =
                window->findChild<QObject *>("quickViewCachedPreview");
            const bool visible = quick && quick->property("visible").toBool();
            const QString imageSource = image
                ? image->property("source").toString() : QString();
            const QString cachedSource = cachedPreview
                ? cachedPreview->property("imageSource").toString() : QString();
            const QString cachedKind = cachedPreview
                ? cachedPreview->property("kind").toString() : QString();
            const bool cachedSourcePresent = cachedPreview
                && cachedKind == QStringLiteral("image")
                && !cachedSource.isEmpty() && imageSource == cachedSource;
            if (spaceState == SWaitOpen) {
                if (visible && image && image->isVisible()
                    && image->property("status").toInt() == 1
                    && cachedSourcePresent) {
                    QImage shot = window->grabWindow();
                    const SamplePoint firstSample = sampleItemPoint(shot, image);
                    const QColor first = firstSample.color;
                    pendingAttempt = QJsonObject();
                    pendingAttempt.insert("warmup", false);
                    pendingAttempt.insert("measured_index", measuredAttempts);
                    // Timestamp after grabWindow(): the sampled frame is the
                    // one which actually contains the cached image pixels.
                    pendingAttempt.insert("key_to_image_ms",
                                          (monoNs() - spaceKeyAt) / 1000000.0);
                    pendingAttempt.insert("key_timestamp",
                        keyCaptured ? QStringLiteral("keypress-event-filter")
                                    : QStringLiteral("before-keyclick"));
                    pendingAttempt.insert("first_pixel", rgbJson(first));
                    pendingAttempt.insert("first_color", colorName(first));
                    pendingAttempt.insert("first_sample_x", firstSample.x);
                    pendingAttempt.insert("first_sample_y", firstSample.y);
                    pendingAttempt.insert("first_cached", isCachedImage(first));
                    QJsonArray firstShotSize;
                    firstShotSize.append(shot.width());
                    firstShotSize.append(shot.height());
                    pendingAttempt.insert("first_shot_size", firstShotSize);
                    pendingAttempt.insert("selection_method", selectionMethod);
                    pendingAttempt.insert("focus_forced", focusForced);
                    const QString shotDir = qEnvironmentVariable("THM_SPACE_SHOT_DIR");
                    if (!shotDir.isEmpty() && !shot.isNull()) {
                        const QString path = shotDir + QStringLiteral("/space-attempt-")
                            + QString::number(attempts.size()) + QStringLiteral("-first.png");
                        if (shot.save(path))
                            pendingAttempt.insert("first_frame_shot", path);
                    }
                    if (auto *preview = window->findChild<QObject *>("previewModel")) {
                        pendingAttempt.insert("preview_kind",
                                              preview->property("kind").toString());
                        pendingAttempt.insert("preview_error",
                                              preview->property("errorCode").toString());
                        pendingAttempt.insert("preview_busy",
                                              preview->property("busy").toBool());
                    }
                    pendingAttempt.insert("image_status",
                                          image->property("status").toInt());
                    pendingAttempt.insert("image_source", imageSource);
                    pendingAttempt.insert("cached_source", cachedSource);
                    pendingAttempt.insert("cached_kind", cachedKind);
                    pendingAttempt.insert("cached_source_match", cachedSourcePresent);
                    firstAttemptFrameAt = t;
                    colorWaitAt = t;
                    spaceState = SColor;
                    if (isLime(first)) {
                        pendingAttempt.insert("settled_pixel", rgbJson(first));
                        pendingAttempt.insert("settled_color", colorName(first));
                        pendingAttempt.insert("settled_sample_x", firstSample.x);
                        pendingAttempt.insert("settled_sample_y", firstSample.y);
                        pendingAttempt.insert("cached_color", true);
                        pendingAttempt.insert("settle_ms", 0.0);
                        settleAttempt(t, false, QImage());
                    }
                    window->update();
                    return;
                }
                if (spaceKeyAt && t - spaceKeyAt > qint64(openTimeoutMs) * 1000000LL) {
                    QJsonObject timeoutAttempt;
                    timeoutAttempt.insert("warmup", false);
                    timeoutAttempt.insert("measured_index", measuredAttempts);
                    timeoutAttempt.insert("key_to_image_ms",
                                          (t - spaceKeyAt) / 1000000.0);
                    timeoutAttempt.insert("key_timestamp",
                        keyCaptured ? QStringLiteral("keypress-event-filter")
                                    : QStringLiteral("before-keyclick"));
                    timeoutAttempt.insert("first_pixel", QJsonArray());
                    timeoutAttempt.insert("first_color", QStringLiteral("invalid"));
                    timeoutAttempt.insert("settled_pixel", QJsonArray());
                    timeoutAttempt.insert("settled_color", QStringLiteral("invalid"));
                    timeoutAttempt.insert("cached_color", false);
                    timeoutAttempt.insert("selection_method", selectionMethod);
                    timeoutAttempt.insert("focus_forced", focusForced);
                    timeoutAttempt.insert("error",
                                          QStringLiteral("timeout_waiting_for_image"));
                    timeoutAttempt.insert("quick_visible", visible);
                    timeoutAttempt.insert("image_status",
                        image ? image->property("status").toInt() : -1);
                    timeoutAttempt.insert("image_source", imageSource);
                    timeoutAttempt.insert("cached_source", cachedSource);
                    timeoutAttempt.insert("cached_kind", cachedKind);
                    timeoutAttempt.insert("cached_source_match", cachedSourcePresent);
                    if (auto *preview = window->findChild<QObject *>("previewModel")) {
                        timeoutAttempt.insert("preview_kind",
                                              preview->property("kind").toString());
                        timeoutAttempt.insert("preview_error",
                                              preview->property("errorCode").toString());
                    }
                    attempts.append(timeoutAttempt);
                    error = QStringLiteral("space_open_timeout");
                    finish();
                    return;
                }
                window->update();
                return;
            }

            // The popup may fade in; keep measuring latency from the first
            // cached-source image frame, but read the settled colour before
            // closing and closing frames.
            QImage settledShot = window->grabWindow();
            const SamplePoint settledSample = sampleItemPoint(settledShot, image);
            const QColor settled = settledSample.color;
            const qint64 waited = t - colorWaitAt;
            if (isLime(settled) || isRed(settled) || waited >= 1000000000LL) {
                pendingAttempt.insert("settled_pixel", rgbJson(settled));
                pendingAttempt.insert("settled_color", colorName(settled));
                pendingAttempt.insert("settled_sample_x", settledSample.x);
                pendingAttempt.insert("settled_sample_y", settledSample.y);
                pendingAttempt.insert("cached_color", isLime(settled));
                pendingAttempt.insert("settle_ms", waited / 1000000.0);
                settleAttempt(t, true, settledShot);
            }
            window->update();
            return;
        }

        if (spaceState == SWaitClose) {
            QObject *quick = window->findChild<QObject *>("quickView");
            const bool stillOpen = quick && quick->property("visible").toBool();
            if (stillOpen) {
                ++closeFrames;
                if (closeFrames == 60 && closeMethod == QStringLiteral("space")) {
                    QTest::keyClick(window.data(), Qt::Key_Escape);
                    closeMethod = QStringLiteral("escape");
                } else if (closeFrames >= 120 && closeMethod != QStringLiteral("api")) {
                    if (quick) QMetaObject::invokeMethod(quick, "close");
                    closeMethod = QStringLiteral("api");
                }
                window->update();
                return;
            }
            ++closedFrames;
            if (closedFrames < 2) {
                window->update();
                return;
            }
            pendingAttempt.insert("close_method", closeMethod);
            attempts.append(pendingAttempt);
            pendingAttempt = QJsonObject();
            ++measuredAttempts;
            closeFrames = 0;
            closedFrames = 0;
            closeMethod = QStringLiteral("space");
            spaceKeyAt = 0;
            keyCaptured = false;
            if (measuredAttempts >= targetAttempts) {
                finish();
                return;
            }
            spaceState = SWaitView;
            window->update();
            return;
        }
        window->update();
    }

    void settleAttempt(qint64 t, bool saveSettled, const QImage &settledShot) {
        if (saveSettled) {
            const QString shotDir = qEnvironmentVariable("THM_SPACE_SHOT_DIR");
            if (!shotDir.isEmpty() && !settledShot.isNull()) {
                const QString path = shotDir + QStringLiteral("/space-attempt-")
                    + QString::number(attempts.size()) + QStringLiteral("-settled.png");
                if (settledShot.save(path))
                    pendingAttempt.insert("settled_frame_shot", path);
            }
        }
        pendingAttempt.insert("settle_after_first_ms",
                              (t - firstAttemptFrameAt) / 1000000.0);
        spaceState = SWaitClose;
        closeMethod = QStringLiteral("space");
        closeFrames = 0;
        closedFrames = 0;
        QTest::keyClick(window.data(), Qt::Key_Space);
    }

    void attachModel(QAbstractItemModel *model) {
        if (!model || modelAttached) return;
        modelAttached = true;
        const QMetaObject *meta = model->metaObject();
        for (int index = 0; index < meta->methodCount(); ++index) {
            const QMetaMethod method = meta->method(index);
            if (method.methodType() != QMetaMethod::Signal) continue;
            const QString name = QString::fromLatin1(method.name());
            if (name == QStringLiteral("destroyed")
                || name == QStringLiteral("objectNameChanged")) continue;
            auto *spy = new QSignalSpy(model, method);
            if (!spy->isValid()) {
                delete spy;
                continue;
            }
            signalSpies.append({name, spy, 0});
        }
    }

    void pollModelSignals() {
        for (auto &entry : signalSpies) {
            const int now = entry.spy->count();
            for (int count = entry.seen; count < now; ++count)
                noteModelSignal(entry.name);
            entry.seen = now;
        }
    }

    void noteModelSignal(const QString &name) {
        if (!measuring) return;
        ++pendingAll;
        ++signalNames[name];
        if (isCandidateSignal(name)) ++pendingCandidate;
    }

    GridStats scanGrid() {
        GridStats stats;
        auto *content = gridView->property("contentItem").value<QQuickItem *>();
        if (!content) return stats;
        for (auto *child : content->childItems()) {
            bool ok = false;
            const int index = child->property("index").toInt(&ok);
            if (!ok || index < 0 || !child->isVisible()) continue;
            if (child->y() + child->height() <= -content->y()
                || child->y() >= -content->y() + gridView->height()) continue;
            ++stats.visible;
            auto *image = child->findChild<QQuickItem *>("gridCachedThumbnail");
            if (image && image->isVisible() && image->property("status").toInt() == 1) {
                ++stats.ready;
                stats.readyImages.append(image);
            }
        }
        return stats;
    }

    int trackReady() {
        int added = 0;
        auto *content = gridView->property("contentItem").value<QQuickItem *>();
        if (!content) return added;
        for (auto *child : content->childItems()) {
            auto *image = child->findChild<QQuickItem *>("gridCachedThumbnail");
            if (!image) continue;
            const bool ready = image->property("status").toInt() == 1;
            if (ready) {
                if (!readySeen.contains(image)) {
                    readySeen.insert(image);
                    ++added;
                    connect(image, &QObject::destroyed, this,
                            [this, image] { readySeen.remove(image); });
                }
            } else if (readySeen.contains(image)) {
                readySeen.remove(image);
            }
        }
        return added;
    }

    void doColorCheck(const GridStats &stats) {
        QImage shot = window->grabWindow();
        if (shot.isNull()) return;
        int samples = 0;
        int lime = 0;
        int red = 0;
        int other = 0;
        int invalid = 0;
        for (auto *image : stats.readyImages) {
            const QColor pixel = sampleItem(shot, image);
            ++samples;
            if (!pixel.isValid()) ++invalid;
            else if (isLime(pixel)) ++lime;
            else if (isRed(pixel)) ++red;
            else ++other;
        }
        colorCheck = QJsonObject();
        colorCheck.insert("samples", samples);
        colorCheck.insert("cached_lime", lime);
        colorCheck.insert("source_red", red);
        colorCheck.insert("other", other);
        colorCheck.insert("invalid", invalid);
        colorCheck.insert("verified",
            samples >= 100 && lime == samples && red == 0 && other == 0 && invalid == 0);
        if (!gridShotPath.isEmpty()) {
            shot.save(gridShotPath);
            colorCheck.insert("screenshot", gridShotPath);
        }
        colorChecked = bool(colorCheck.value("verified").toBool());
        if (!colorChecked) ++colorAttempts;
    }

    bool moveScroll() {
        const qreal origin = gridView->property("originY").toDouble();
        const qreal range = gridView->property("contentHeight").toDouble()
            - gridView->height();
        if (range <= 1.0) {
            error = QStringLiteral("grid_has_no_scroll_range");
            finish();
            return false;
        }
        scrollY += static_cast<qint64>(scrollDir) * movePx;
        if (scrollY >= range) {
            scrollY = static_cast<qint64>(range);
            scrollDir = -1;
        } else if (scrollY <= 0) {
            scrollY = 0;
            scrollDir = 1;
        }
        gridView->setProperty("contentY", origin + scrollY);
        movedSinceLastFrame = true;
        return true;
    }

    void beginMeasurement(qint64 t) {
        measuring = true;
        intervalsUs.clear();
        visibleArr.clear();
        readyArr.clear();
        newReadyArr.clear();
        modelCandidateArr.clear();
        modelAllArr.clear();
        qualifiedArr.clear();
        movedArr.clear();
        pendingAll = 0;
        pendingCandidate = 0;
        signalNames.clear();
        for (auto &entry : signalSpies) entry.seen = entry.spy->count();
        readySeen.clear();
        readyEvents = 0;
        qualifiedFrames = 0;
        lastFrameAt = t;
        scrollY = 0;
        scrollDir = 1;
        pauseFrames = 0;
        unqualifiedRun = 0;
        prevQualified = true;
        movedSinceLastFrame = false;
        colorChecked = false;
        colorAttempts = 0;
        colorCheck = QJsonObject();
        visibleMin = INT_MAX;
        readyMin = INT_MAX;
        trackReady(); // Ignore thumbnails that were already ready before scrolling.
        moveScroll();
    }

    void frameGrid(qint64 t) {
        if (!resized) {
            window->resize(windowWidth, windowHeight);
            resized = true;
            window->update();
            return;
        }
        auto *owner = ensureOwner();
        if (!gridView) {
            gridView = visibleItem(window, QStringLiteral("gridViewport"));
            if (!gridView) {
                auto *listViewport = visibleItem(window, QStringLiteral("listViewport"));
                if (!listViewport) {
                    if (switchTries >= 5 && switchFrames > 120) {
                        error = QStringLiteral("grid_mode_not_reached");
                        finish();
                        return;
                    }
                    ++switchFrames;
                    window->update();
                    return;
                }
                if (!switched || (switchTries < 5 && switchFrames > 120)) {
                    if (listViewport->property("count").toInt() == rows
                        && !(folderModel && folderModel->property("busy").toBool())
                        && window->isActive()) {
                        if (owner && !owner->hasActiveFocus()) {
                            owner->forceActiveFocus();
                            switchFocusForced = true;
                        }
                        QTest::keyClick(window.data(), Qt::Key_1, Qt::ControlModifier);
                        switched = true;
                        ++switchTries;
                        switchFrames = 0;
                    }
                } else {
                    ++switchFrames;
                }
                window->update();
                return;
            }
        }
        if (!folderModel) folderModel = window->findChild<QObject *>("folderModel");
        auto *model = qobject_cast<QAbstractItemModel *>(folderModel.data());
        if (!model && owner) {
            model = qobject_cast<QAbstractItemModel *>(
                owner->property("activeDirectoryModel").value<QObject *>());
        }
        if (gridView->property("count").toInt() != rows
            || (folderModel && folderModel->property("busy").toBool())) {
            window->update();
            return;
        }
        if (!modelAttached && model) attachModel(model);

        if (!measuring) {
            const GridStats stats = scanGrid();
            if (stats.visible >= 100 && stats.ready == stats.visible) {
                beginMeasurement(t);
            }
            window->update();
            return;
        }

        const GridStats stats = scanGrid();
        const bool qualified = stats.visible >= 100 && stats.ready == stats.visible;
        const int addedReady = trackReady();
        readyEvents += addedReady;
        pollModelSignals();
        if (lastFrameAt) {
            intervalsUs.append(t - lastFrameAt);
            visibleArr.append(stats.visible);
            readyArr.append(stats.ready);
            newReadyArr.append(addedReady);
            modelAllArr.append(pendingAll);
            modelCandidateArr.append(pendingCandidate);
            const bool qualifies = movedSinceLastFrame && prevQualified && qualified;
            qualifiedArr.append(qualifies);
            movedArr.append(movedSinceLastFrame);
            pendingAll = 0;
            pendingCandidate = 0;
            if (qualifies) ++qualifiedFrames;
        }
        if (!colorChecked && qualified && (colorAttempts < 8 || qualifiedFrames % 100 == 0))
            doColorCheck(stats);
        if (qualified) {
            visibleMin = qMin(visibleMin, stats.visible);
            readyMin = qMin(readyMin, stats.ready);
            unqualifiedRun = 0;
        } else {
            ++unqualifiedRun;
        }
        if (qualifiedFrames >= targetFrames && colorChecked) {
            finish();
            return;
        }

        if (pauseFrames > 0) {
            --pauseFrames;
            movedSinceLastFrame = false;
        } else if (!qualified && unqualifiedRun > 30) {
            pauseFrames = 12;
            unqualifiedRun = 0;
            movedSinceLastFrame = false;
        } else if (!moveScroll()) {
            return;
        }
        prevQualified = qualified;
        lastFrameAt = t;
        window->update();
    }

    void timeoutHit() {
        if (finished) return;
        timedOut = true;
        if (mode == QStringLiteral("grid")) {
            if (!measuring) {
                error = QStringLiteral("grid_initial_ready_timeout");
                const GridStats stats = scanGrid();
                visibleMin = stats.visible;
                readyMin = stats.ready;
                if (window && !gridShotPath.isEmpty()) window->grabWindow().save(gridShotPath);
            } else if (qualifiedFrames < targetFrames) {
                error = QStringLiteral("grid_measurement_timeout");
            }
        } else if (measuredAttempts < targetAttempts) {
            error = QStringLiteral("space_attempts_timeout");
        }
        finish();
    }

    void finish() {
        if (finished) return;
        finished = true;
        QJsonObject report;
        report.insert("mode", mode);
        report.insert("rows", rows);
        report.insert("width", windowWidth);
        report.insert("height", windowHeight);
        report.insert("frames_seen", totalFrames);
        report.insert("elapsed_ms", (monoNs() - constructedAt) / 1000000.0);
        report.insert("timed_out", timedOut);
        if (!error.isEmpty()) report.insert("error", error);

        if (mode == QStringLiteral("space")) {
            report.insert("attempts", attempts);
            report.insert("measured_attempts", measuredAttempts);
            report.insert("target_attempts", targetAttempts);
            report.insert("selection_method", selectionMethod);
            report.insert("focus_forced", focusForced);
            if (ownerView) report.insert("selected_index",
                                         ownerView->property("currentIndex").toInt());
            if (folderModel) {
                report.insert("model_count", folderModel->property("count").toInt());
                report.insert("model_busy", folderModel->property("busy").toBool());
            }
        } else {
            QJsonArray intervals;
            QJsonArray qualified;
            QJsonArray moved;
            QJsonArray visibleItems;
            QJsonArray readyItems;
            QJsonArray newReady;
            QJsonArray modelCandidate;
            QJsonArray modelAll;
            for (qint64 value : intervalsUs) intervals.append(value);
            for (bool value : qualifiedArr) qualified.append(value);
            for (bool value : movedArr) moved.append(value);
            for (int value : visibleArr) visibleItems.append(value);
            for (int value : readyArr) readyItems.append(value);
            for (int value : newReadyArr) newReady.append(value);
            for (int value : modelCandidateArr) modelCandidate.append(value);
            for (int value : modelAllArr) modelAll.append(value);
            QJsonObject names;
            for (auto it = signalNames.cbegin(); it != signalNames.cend(); ++it)
                names.insert(it.key(), it.value());
            report.insert("intervals_us", intervals);
            report.insert("qualified", qualified);
            report.insert("moved", moved);
            report.insert("visible_items", visibleItems);
            report.insert("ready_items", readyItems);
            report.insert("new_ready", newReady);
            report.insert("model_candidate_counts", modelCandidate);
            report.insert("model_all_counts", modelAll);
            report.insert("model_signal_names", names);
            report.insert("ready_events", readyEvents);
            report.insert("qualified_frames", qualifiedFrames);
            report.insert("target_frames", targetFrames);
            report.insert("visible_min", visibleMin == INT_MAX ? -1 : visibleMin);
            report.insert("ready_min", readyMin == INT_MAX ? -1 : readyMin);
            report.insert("color_check", colorCheck);
            report.insert("screenshot", gridShotPath);
            report.insert("model_attached", modelAttached);
            report.insert("switched", switched);
            report.insert("switch_tries", switchTries);
            report.insert("switch_focus_forced", switchFocusForced);
            report.insert("scroll_range",
                gridView ? gridView->property("contentHeight").toDouble()
                    - gridView->height() : -1.0);
        }
        const QByteArray json = QJsonDocument(report).toJson(QJsonDocument::Compact);
        std::fprintf(stdout, "THM_PROBE_JSON %s\n", json.constData());
        std::fflush(stdout);
        QCoreApplication::quit();
    }
};

void install() {
    if (!qEnvironmentVariableIsSet("THM_PROBE_MODE")) return;
    new Observer(qApp);
    qunsetenv("LD_PRELOAD");
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(install)
'''


class Report:
    def __init__(self, covered_ids: set[str] | None = None) -> None:
        self.passes = 0
        self.failures = 0
        self.rows: list[dict] = []
        self.covered_ids = set(covered_ids) if covered_ids is not None else None

    def check(self, rid: str, name: str, ok: bool, detail: str) -> bool:
        if ok:
            self.passes += 1
            status = "PASS"
        else:
            self.failures += 1
            status = "FAIL"
        line = f"{status} {rid} {name}: {detail}"
        print(line, flush=True)
        self.rows.append({"status": status, "id": rid, "name": name, "detail": detail})
        return ok

    def emit(self) -> int:
        covered = (len(self.covered_ids) if self.covered_ids is not None
                   else len({row["id"] for row in self.rows}))
        print(
            f"SUMMARY thumbnail-render: {self.passes} PASS, "
            f"{self.failures} FAIL/GAP; {covered} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


class _SilentReport(Report):
    """Collect oracle rows without printing them as separate suite results."""

    def __init__(self) -> None:
        super().__init__()

    def check(self, rid: str, name: str, ok: bool, detail: str) -> bool:
        self.rows.append({
            "status": "PASS" if ok else "FAIL",
            "id": rid,
            "name": name,
            "detail": detail,
        })
        if ok:
            self.passes += 1
        else:
            self.failures += 1
        return ok


def space_oracle_rows(data: dict, target: int) -> dict[str, str]:
    capture = _SilentReport()
    check_space(capture, data, argparse.Namespace(space_attempts=target))
    return {row["name"]: row["status"] for row in capture.rows}


def grid_oracle_rows(data: dict, target_frames: int) -> dict[str, str]:
    capture = _SilentReport()
    check_grid(capture, data, argparse.Namespace(grid_target_frames=target_frames),
               Path("."), notifications_only=True)
    return {row["name"]: row["status"] for row in capture.rows}


def rgb(value) -> tuple[int, int, int] | None:
    if not isinstance(value, (list, tuple)) or len(value) != 3:
        return None
    channels: list[int] = []
    for part in value:
        if isinstance(part, bool) or not isinstance(part, (int, float)):
            return None
        if isinstance(part, float):
            if not math.isfinite(part) or not part.is_integer():
                return None
            part = int(part)
        if not 0 <= part <= 255:
            return None
        channels.append(part)
    return channels[0], channels[1], channels[2]


def is_lime(value) -> bool:
    colour = rgb(value)
    return colour is not None and colour[1] >= 200 and colour[0] <= 60 and colour[2] <= 60


def is_red(value) -> bool:
    colour = rgb(value)
    return colour is not None and colour[0] >= 200 and colour[1] <= 60 and colour[2] <= 60


def is_cached_green(value) -> bool:
    colour = rgb(value)
    return (colour is not None and colour[1] >= 60
            and colour[1] > colour[0] + 30 and colour[1] > colour[2] + 30)


SPACE_LIMIT_MS = 60.0
SPACE_KEY_TIMESTAMP = "keypress-event-filter"


def nearest_rank_p99_ms(values_us: list[int]) -> float:
    ordered = sorted(values_us)
    index = max(0, min(len(ordered) - 1, math.ceil(0.99 * len(ordered)) - 1))
    return ordered[index] / 1_000_000.0


def fs_type(path: Path) -> str:
    result = subprocess.run(
        ["findmnt", "-n", "-o", "FSTYPE", "-T", str(path)],
        check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    return result.stdout.strip()


def ensure_disk_dir(path: Path) -> None:
    path.mkdir(parents=True, exist_ok=True)
    kind = fs_type(path)
    if kind in {"tmpfs", "ramfs"}:
        raise SystemExit(f"{path}: refusing {kind}; use a disk-backed directory")
    (path / "runtime").mkdir(exist_ok=True)
    (path / "runtime").chmod(0o700)
    (path / "tmp").mkdir(exist_ok=True)


def prepare_fixture(base: Path, count: int, source_size: int) -> None:
    ensure_disk_dir(base)
    home = base / "home"
    home.mkdir(parents=True, exist_ok=True)
    cache = base / "cache" / "thumbnails" / "large"
    cache.mkdir(parents=True, exist_ok=True)

    for name in ("config", "data", "state"):
        (base / name).mkdir(parents=True, exist_ok=True)
    source = io.BytesIO()
    Image.new("RGB", (source_size, source_size), (255, 0, 0)).save(source, "PNG")
    source_bytes = source.getvalue()
    thumb = Image.new("RGB", (128, 128), (0, 255, 0))
    for index in range(count):
        path = home / f"{index:05d}.png"
        path.write_bytes(source_bytes)
        stat = path.stat()
        uri = path.as_uri()
        info = PngInfo()
        info.add_text("Thumb::URI", uri)
        info.add_text("Thumb::MTime", str(int(stat.st_mtime)))
        info.add_text("Thumb::Size", str(stat.st_size))
        info.add_text("Software", "Independent thumbnail-render fixture")
        digest = hashlib.md5(uri.encode("utf-8")).hexdigest()
        cached = cache / f"{digest}.png"
        thumb.save(cached, pnginfo=info)
        cached.chmod(0o600)


def fixture_env(base: Path) -> dict[str, str]:
    return {
        "HOME": str(base / "home"),
        "PATH": "/usr/bin:/bin",
        "TMPDIR": str(base / "tmp"),
        "XDG_RUNTIME_DIR": str(base / "runtime"),
        "XDG_CACHE_HOME": str(base / "cache"),
        "XDG_CONFIG_HOME": str(base / "config"),
        "XDG_DATA_HOME": str(base / "data"),
        "XDG_STATE_HOME": str(base / "state"),
        "QT_QPA_PLATFORM": "offscreen",
        "QT_QUICK_BACKEND": "software",
    }


def build_probe(work: Path) -> Path:
    source = work / "thumbnail_render_probe.cpp"
    source.write_text(PROBE_SOURCE, encoding="utf-8")
    probe = work / "thumbnail_render_probe.so"
    flags = subprocess.check_output(
        ["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True
    ).split()
    subprocess.run(
        ["c++", "-fPIC", "-shared", "-std=c++20", "-O2",
         str(source), "-o", str(probe), *flags],
        check=True,
    )
    return probe


def parse_probe_stdout(text: str):
    report = None
    for line in text.splitlines():
        if line.startswith("THM_PROBE_JSON "):
            report = json.loads(line[len("THM_PROBE_JSON "):])
    return report


def run_probe(binary: Path, probe: Path, base: Path, artifacts: Path,
              mode: str, args, timeout: int):
    env = fixture_env(base)
    env["LD_PRELOAD"] = str(probe)
    env["THM_PROBE_MODE"] = mode
    env["THM_ROWS"] = "1" if mode == "space" else str(args.files)
    env["THM_WIDTH"] = str(args.width)
    env["THM_HEIGHT"] = str(args.height)
    env["THM_SPACE_ATTEMPTS"] = str(args.space_attempts)
    env["THM_OPEN_TIMEOUT_MS"] = str(args.open_timeout_ms)
    env["THM_GRID_TARGET_FRAMES"] = str(args.grid_target_frames)
    env["THM_GRID_MOVE_PX"] = str(args.grid_move_px)
    env["THM_SPACE_SHOT_DIR"] = str(artifacts)
    env["THM_GRID_SHOT"] = str(artifacts / "grid.png")
    env["THM_TIMEOUT_MS"] = str(args.probe_timeout_ms if mode == "space"
                                else args.grid_timeout_ms)
    result = subprocess.run(
        [str(binary)], cwd=str(base), env=env, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True, timeout=timeout, check=False,
    )
    (artifacts / f"{mode}.stdout.log").write_text(result.stdout, encoding="utf-8")
    (artifacts / f"{mode}.stderr.log").write_text(result.stderr, encoding="utf-8")
    if result.returncode != 0:
        raise RuntimeError(
            f"{mode} app exit={result.returncode}; stderr written to "
            f"{artifacts / (mode + '.stderr.log')}")
    report = parse_probe_stdout(result.stdout)
    if report is None:
        raise RuntimeError(
            f"{mode} probe produced no THM_PROBE_JSON line; see "
            f"{artifacts / (mode + '.stdout.log')}")
    return report


def finite_number(value) -> float | None:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    number = float(value)
    if not math.isfinite(number):
        return None
    return number


def brief_list(items: list, limit: int = 12) -> str:
    shown = items[:limit]
    suffix = f" (+{len(items) - limit} more)" if len(items) > limit else ""
    return f"{shown}{suffix}"


def short_value(value, limit: int = 120) -> str:
    text = repr(value)
    if len(text) <= limit:
        return text
    return f"{text[:limit]}... ({len(text)} chars)"


def validate_space_measurement(data, target: int) -> tuple[list[dict], list[str]]:
    issues: list[str] = []
    if not isinstance(data, dict):
        return [], ["probe report is not a JSON object"]
    attempts = data.get("attempts")
    if not isinstance(attempts, list):
        return [], ["report.attempts is missing or not a list"]
    if data.get("mode") != "space":
        issues.append(f"mode={data.get('mode')!r}, expected 'space'")
    if data.get("rows") != 1:
        issues.append(f"rows={data.get('rows')!r}, expected 1")
    if data.get("target_attempts") != target:
        issues.append(
            f"target_attempts={data.get('target_attempts')!r}, expected {target}")
    if data.get("measured_attempts") != target:
        issues.append(
            f"measured_attempts={data.get('measured_attempts')!r}, expected {target}")
    if data.get("timed_out") is not False:
        issues.append(f"timed_out={data.get('timed_out')!r}, expected false")
    if data.get("error"):
        issues.append(f"probe error={data.get('error')!r}")
    if data.get("selection_method") not in {"mouse", "model-fallback"}:
        issues.append(
            f"selection_method={data.get('selection_method')!r}, "
            "expected 'mouse' or 'model-fallback'")
    if data.get("selected_index") != 0:
        issues.append(f"selected_index={data.get('selected_index')!r}, expected 0")

    measured: list[dict] = []
    for index, item in enumerate(attempts):
        if not isinstance(item, dict):
            issues.append(f"attempts[{index}] is not an object")
            continue
        measured.append(item)

    if len(measured) != target:
        issues.append(
            f"expected {target} measured opens including the first opening after "
            f"launch, got {len(measured)}")

    for ordinal, item in enumerate(measured):
        label = f"measured[{ordinal}]"
        warmup = item.get("warmup")
        if warmup is not False and warmup is not None:
            issues.append(
                f"{label} warmup={warmup!r}; every opening, including the first "
                "after launch, must be measured")
        if item.get("measured_index") != ordinal:
            issues.append(
                f"{label} measured_index={item.get('measured_index')!r}, "
                f"expected {ordinal}")
        if item.get("error"):
            issues.append(f"{label} error={item.get('error')!r}")
        latency = finite_number(item.get("key_to_image_ms"))
        if latency is None or latency < 0:
            issues.append(
                f"{label} key_to_image_ms={item.get('key_to_image_ms')!r} "
                "is not finite and non-negative")
        if item.get("key_timestamp") != SPACE_KEY_TIMESTAMP:
            issues.append(
                f"{label} key_timestamp={item.get('key_timestamp')!r}, "
                f"expected {SPACE_KEY_TIMESTAMP!r}")
        status = item.get("image_status")
        if isinstance(status, bool) or status != 1:
            issues.append(
                f"{label} image_status={status!r}, expected Image.Ready (1)")
        image_source = item.get("image_source")
        cached_source = item.get("cached_source")
        if not isinstance(image_source, str) or not image_source:
            issues.append(
                f"{label} image_source={short_value(image_source)} is missing")
        if not isinstance(cached_source, str) or not cached_source:
            issues.append(
                f"{label} cached_source={short_value(cached_source)} is missing")
        if item.get("first_cached") is not True:
            issues.append(f"{label} first_cached={item.get('first_cached')!r}; the sampled "
                          "first frame did not contain cached-image pixels")
        if (isinstance(image_source, str) and isinstance(cached_source, str)
                and image_source != cached_source):
            issues.append(
                f"{label} image_source={short_value(image_source)} differs from "
                f"cached_source={short_value(cached_source)}; latency was not "
                "captured on the cached preview frame")
        if item.get("cached_kind") != "image":
            issues.append(
                f"{label} cached_kind={item.get('cached_kind')!r}, expected 'image'")
        if item.get("cached_source_match") is not True:
            issues.append(
                f"{label} cached_source_match={item.get('cached_source_match')!r}, "
                "expected true")
        if item.get("selection_method") not in {"mouse", "model-fallback"}:
            issues.append(
                f"{label} selection_method={item.get('selection_method')!r} is invalid")
    return measured, issues


def space_frame_evidences(item: dict) -> tuple[list[dict], list[str]]:
    evidences: list[dict] = []
    problems: list[str] = []
    for kind in ("first", "settled"):
        path_value = item.get(f"{kind}_frame_shot")
        if not path_value:
            continue
        x = item.get(f"{kind}_sample_x")
        y = item.get(f"{kind}_sample_y")
        reported = item.get(f"{kind}_pixel")
        if not isinstance(path_value, str) or not path_value:
            problems.append(f"{kind} frame screenshot path={path_value!r} is invalid")
            continue
        path = Path(path_value)
        if not path.is_file():
            problems.append(f"{kind} frame screenshot does not exist: {path}")
            continue
        if (isinstance(x, bool) or not isinstance(x, int)
                or isinstance(y, bool) or not isinstance(y, int)):
            problems.append(
                f"{kind} frame sample coordinates x={x!r}, y={y!r} are invalid")
            continue
        try:
            with Image.open(path) as frame:
                image = frame.convert("RGB")
                if x < 0 or y < 0 or x >= image.width or y >= image.height:
                    problems.append(
                        f"{kind} frame sample ({x},{y}) lies outside "
                        f"{image.width}x{image.height} screenshot {path}")
                    continue
                pixel = image.getpixel((x, y))
        except Exception as exc:
            problems.append(f"cannot read {kind} frame screenshot {path}: {exc}")
            continue
        evidences.append({
            "kind": kind,
            "path": path,
            "pixel": list(pixel),
            "reported": reported,
        })
    if not evidences and not problems:
        problems.append("no saved first/settled frame screenshot")
    return evidences, problems


def check_space(report: Report, data: dict, args) -> None:
    safe = data if isinstance(data, dict) else {}
    measured, issues = validate_space_measurement(data, args.space_attempts)
    complete = not issues
    report.check(
        "REQ-THM-071", "space-measurement-complete", complete,
        (f"{len(measured)} measured opens including the first opening after launch, "
         f"target={args.space_attempts}, selection={safe.get('selection_method')}, "
         f"focus_forced={safe.get('focus_forced')}; every latency starts at a "
         f"captured Space key press on Image.Ready with image.source equal to "
         f"cachedPreview.imageSource")
        if complete else
        (f"expected {args.space_attempts} measured opens including the first "
         f"opening after launch, no probe/attempt errors, captured key timestamps "
         f"and Image.Ready on the cached preview source; got {len(measured)} "
         f"measured opens, warmup_flags={[item.get('warmup') for item in measured]}, "
         f"timed_out={safe.get('timed_out')}, probe_error={safe.get('error')}; "
         f"issues={brief_list(issues)}"),
    )

    if not complete:
        raw_latencies = [item.get("key_to_image_ms") for item in measured]
        raw_settled = [item.get("settled_color") for item in measured]
        report.check(
            "REQ-THM-071", "space-to-first-image-frame-60ms", False,
            "latency not evaluated because the Space measurement is incomplete; "
            f"issues={brief_list(issues, 8)}; "
            f"attempt_latencies_ms={raw_latencies}; "
            f"key_timestamps={[item.get('key_timestamp') for item in measured]}; "
            f"cached_source_match={[item.get('cached_source_match') for item in measured]}; "
            f"image_sources={[short_value(item.get('image_source')) for item in measured]}; "
            f"cached_sources={[short_value(item.get('cached_source')) for item in measured]}",
        )
        report.check(
            "REQ-THM-071", "cached-color-reaches-settled-frame", False,
            "cached-color evidence not evaluated because the Space measurement is "
            f"incomplete; issues={brief_list(issues, 8)}; "
            f"settled_colors={raw_settled}; "
            f"cached_color_flags={[item.get('cached_color') for item in measured]}",
        )
        return

    latencies = [float(item["key_to_image_ms"]) for item in measured]
    maximum = max(latencies)
    median = sorted(latencies)[len(latencies) // 2]
    indices = [item.get("measured_index") for item in measured]
    timestamps = [item.get("key_timestamp") for item in measured]
    report.check(
        "REQ-THM-071", "space-to-first-image-frame-60ms",
        maximum <= SPACE_LIMIT_MS,
        (f"max={maximum:.3f} ms <= 60.000 ms; median={median:.3f} ms; "
         f"attempts_ms={[round(value, 3) for value in latencies]}; "
         f"measured_indices={indices}; key_timestamps={timestamps}; "
         f"image_source_equals_cached_source=true on every measured open")
        if maximum <= SPACE_LIMIT_MS else
        (f"max={maximum:.3f} ms exceeds 60.000 ms; median={median:.3f} ms; "
         f"attempts_ms={[round(value, 3) for value in latencies]}; "
         f"measured_indices={indices}; key_timestamps={timestamps}; "
         f"first_colors={[item.get('first_color') for item in measured]}; "
         f"image_sources={[short_value(item.get('image_source')) for item in measured]}; "
         f"cached_sources={[short_value(item.get('cached_source')) for item in measured]}"),
    )

    failures: list[str] = []
    verified_screenshots = 0
    for ordinal, item in enumerate(measured):
        label = f"measured[{ordinal}]"
        pixel = item.get("settled_pixel")
        if not is_lime(pixel):
            failures.append(
                f"{label} settled_pixel={pixel!r} "
                f"settled_color={item.get('settled_color')!r} is not cached lime")
        if item.get("cached_color") is not True:
            failures.append(
                f"{label} cached_color={item.get('cached_color')!r}, expected true")
        settle_ms = finite_number(item.get("settle_ms"))
        if settle_ms is None or settle_ms < 0:
            failures.append(
                f"{label} settle_ms={item.get('settle_ms')!r} "
                "is not finite and non-negative")
        evidences, problems = space_frame_evidences(item)
        for problem in problems:
            failures.append(f"{label} {problem}")
        for evidence in evidences:
            actual = evidence["pixel"]
            if evidence["kind"] == "settled":
                shown = is_lime(actual)
                expected = "cached lime"
            else:
                shown = is_cached_green(actual)
                expected = "cached green"
            if not shown:
                failures.append(
                    f"{label} {evidence['kind']} screenshot pixel {actual!r} at the "
                    f"reported sample coordinates is not {expected} in "
                    f"{evidence['path']}")
            else:
                verified_screenshots += 1
    colours_ok = not failures
    report.check(
        "REQ-THM-071", "cached-color-reaches-settled-frame", colours_ok,
        (f"all {len(measured)} settled frames show cached lime; "
         f"cached_color=true on every measured open; "
         f"{verified_screenshots} saved first/settled frame screenshots "
         f"independently show cached green (first, fade-tolerant) and cached "
         f"lime (settled) at the sampled coordinates; "
         f"first_pixels={[item.get('first_pixel') for item in measured]}; "
         f"settle_ms={[round(float(item.get('settle_ms', 0)), 3) for item in measured]}")
        if colours_ok else
        (f"{len(failures)} cached-color evidence failure(s) across "
         f"{len(measured)} measured opens: {brief_list(failures)}; "
         f"first_colors={[item.get('first_color') for item in measured]}; "
         f"settled_colors={[item.get('settled_color') for item in measured]}; "
         f"a red settled frame means the original was decoded instead of cached data"),
    )


def screenshot_pixel_counts(path: Path) -> tuple[int, int] | None:
    if not path.is_file():
        return None
    with Image.open(path) as frame:
        image = frame.convert("RGB")
        lime = 0
        red = 0
        colours = image.getcolors(maxcolors=image.width * image.height)
        for count, (r, g, b) in colours or []:
            if g >= 200 and r <= 60 and b <= 60:
                lime += count
            elif r >= 200 and g <= 60 and b <= 60:
                red += count
        return lime, red


def check_grid(report: Report, data: dict, args, artifacts: Path,
               notifications_only: bool = False) -> None:
    def check_093(name: str, ok: bool, detail: str) -> None:
        if not notifications_only:
            report.check("REQ-THM-093", name, ok, detail)

    intervals = data.get("intervals_us", [])
    qualified = data.get("qualified", [])
    moved = data.get("moved", [])
    visible = data.get("visible_items", [])
    ready = data.get("ready_items", [])
    candidate = data.get("model_candidate_counts", [])
    model_all = data.get("model_all_counts", [])
    names = ("intervals_us", "qualified", "moved", "visible_items", "ready_items",
             "model_candidate_counts", "model_all_counts")
    lengths = {name: len(data.get(name, [])) for name in names}
    aligned = len(set(lengths.values())) == 1 and len(intervals) > 0
    check_093("grid-trace-aligned", aligned,
        f"intervals={len(intervals)}, frames_seen={data.get('frames_seen')}, "
        f"qualified={data.get('qualified_frames')}, target={data.get('target_frames')}, "
        f"scroll_range={data.get('scroll_range')}"
        if aligned else f"misaligned trace lengths={lengths}; error={data.get('error')}",
    )
    if not aligned:
        report.check(
            "REQ-THM-029", "thumbnail-model-notification-batches", False,
            f"model notification trace unavailable: misaligned trace lengths={lengths}; "
            f"error={data.get('error')}, model_attached={data.get('model_attached')}",
        )
        return

    inconsistent = [
        index for index, is_qualified in enumerate(qualified)
        if is_qualified and (not moved[index] or int(visible[index]) < 100
                             or int(ready[index]) < int(visible[index]))
    ]
    check_093("100-visible-ready-in-qualified-frames", not inconsistent,
        (f"every qualified frame is a moving frame with >=100 visible and all visible "
         f"ready; visible_min={data.get('visible_min')}, "
         f"ready_min={data.get('ready_min')}, "
         f"qualified_frames={sum(1 for q in qualified if q)}")
        if not inconsistent else
        f"{len(inconsistent)} qualified frames violate the 100-ready precondition: "
        f"{inconsistent[:10]}",
    )

    qualified_indices = [index for index, flag in enumerate(qualified) if flag]
    enough = (len(qualified_indices) >= args.grid_target_frames
              and bool(data.get("color_check", {}).get("verified"))
              and not data.get("timed_out"))
    check_093("grid-measurement-complete", enough,
        (f"{len(qualified_indices)} moving qualified frames >= {args.grid_target_frames}; "
         f"color_verified={data.get('color_check', {}).get('verified')}")
        if enough else
        (f"qualified={len(qualified_indices)} target={args.grid_target_frames}, "
         f"moving_qualified={sum(1 for i in qualified_indices if moved[i])}, "
         f"color_verified={data.get('color_check', {}).get('verified')}, "
         f"error={data.get('error')}, timed_out={data.get('timed_out')}"),
    )

    if qualified_indices:
        values = [int(intervals[index]) for index in qualified_indices]
        p99 = nearest_rank_p99_ms(values)
        check_093(
            "grid-scroll-frame-p99-16.7ms", p99 <= 16.7,
            (f"p99={p99:.3f} ms <= 16.700 ms over {len(values)} moving qualified "
             f"frames; visible_min={data.get('visible_min')}, "
             f"ready_min={data.get('ready_min')}, width={data.get('width')}x{data.get('height')}")
            if p99 <= 16.7 else
            (f"p99={p99:.3f} ms exceeds 16.700 ms over {len(values)} moving qualified "
             f"frames; visible_min={data.get('visible_min')}, "
             f"ready_min={data.get('ready_min')}, width={data.get('width')}x{data.get('height')}"),
        )
    else:
        check_093(
            "grid-scroll-frame-p99-16.7ms", False,
            "no moving frame had >=100 visible ready thumbnails; p99 not measurable",
        )

    check = data.get("color_check", {})
    samples = int(check.get("samples", 0))
    lime = int(check.get("cached_lime", 0))
    red = int(check.get("source_red", 0))
    other = int(check.get("other", 0))
    invalid = int(check.get("invalid", 0))
    shot_path = Path(str(check.get("screenshot") or data.get("screenshot") or ""))
    counts = screenshot_pixel_counts(shot_path) if str(shot_path) else None
    shot_ok = counts is not None and counts[0] > counts[1] and counts[0] > 0
    colour_ok = (samples >= 100 and lime == samples and red == 0
                 and other == 0 and invalid == 0 and shot_ok)
    check_093("100-cached-colors-on-rendered-grid", colour_ok,
        (f"{samples} visible centres all cached lime; independent screenshot "
         f"lime_pixels={counts[0]}, red_pixels={counts[1]}, shot={shot_path}")
        if colour_ok else
        (f"samples={samples}, lime={lime}, red={red}, other={other}, invalid={invalid}; "
         f"screenshot_lime={counts[0] if counts else None}, "
         f"screenshot_red={counts[1] if counts else None}, shot={shot_path}"),
    )

    ready_events = int(data.get("ready_events", 0))
    candidate_total = sum(int(value) for value in candidate)
    all_total = sum(int(value) for value in model_all)
    max_per_frame = max((int(value) for value in candidate), default=0)
    max_all_per_frame = max((int(value) for value in model_all), default=0)
    raw_signal_names = data.get("model_signal_names")
    signal_names: dict[str, int] = {}
    if isinstance(raw_signal_names, dict):
        for name, value in raw_signal_names.items():
            if not isinstance(name, str):
                continue
            try:
                count = int(value)
            except (TypeError, ValueError):
                continue
            if count > 0:
                signal_names[name] = count
    candidate_signal_names = {
        name: count for name, count in signal_names.items()
        if is_candidate_model_signal(name)
    }
    candidate_named_total = sum(candidate_signal_names.values())
    exercised = (ready_events > 0 and candidate_total > 0
                 and candidate_named_total > 0)
    named_consistent = candidate_named_total == candidate_total
    batched = (max_per_frame <= 1 and candidate_total <= len(intervals)
               and max_all_per_frame <= 1 and all_total <= len(intervals))
    reasons: list[str] = []
    if ready_events <= 0:
        reasons.append("no thumbnail ready events observed")
    if candidate_total <= 0:
        reasons.append(
            "no thumbnail/model notification was emitted while thumbnails became ready")
    if candidate_total > 0 and candidate_named_total <= 0:
        reasons.append(
            "notification counts are not backed by any candidate model signal name")
    if not named_consistent:
        reasons.append(
            f"candidate signal name total {candidate_named_total} != "
            f"counted notifications {candidate_total}")
    if max_per_frame > 1:
        reasons.append(
            f"one frame had {max_per_frame} thumbnail notifications > 1")
    if candidate_total > len(intervals):
        reasons.append(
            f"{candidate_total} notifications exceed {len(intervals)} frame intervals")
    if max_all_per_frame > 1:
        reasons.append(
            f"one frame had {max_all_per_frame} all model signals > 1")
    if all_total > len(intervals):
        reasons.append(
            f"{all_total} all model signals exceed {len(intervals)} frame intervals")
    report.check(
        "REQ-THM-029", "thumbnail-model-notification-batches",
        exercised and named_consistent and batched,
        (f"ready_events={ready_events}, candidate_notifications={candidate_total} "
         f"<= frame_intervals={len(intervals)}, max_candidate_per_frame={max_per_frame} "
         f"<= 1; candidate_signals={candidate_signal_names}; "
         f"max_all_model_signals_per_frame={max_all_per_frame}; "
         f"signals={signal_names}")
        if exercised and named_consistent and batched else
        (f"ready_events={ready_events}, candidate_notifications={candidate_total}, "
         f"frame_intervals={len(intervals)}, max_candidate_per_frame={max_per_frame}, "
         f"candidate_signals={candidate_signal_names}, "
         f"non_candidate_model_signals={all_total - candidate_total}, "
         f"all_model_signals={all_total}, max_all_per_frame={max_all_per_frame}, "
         f"signals={signal_names}, model_attached={data.get('model_attached')}; "
         f"reasons: {'; '.join(reasons)}"),
    )


def self_tests(base: Path, report: Report) -> None:
    complete_name = "space-measurement-complete"
    latency_name = "space-to-first-image-frame-60ms"
    colour_name = "cached-color-reaches-settled-frame"
    expected_names = (complete_name, latency_name, colour_name)

    with tempfile.TemporaryDirectory(prefix="oracle-self-test-", dir=base) as temp:
        frames = Path(temp)
        lime_first = frames / "first-lime.png"
        faded_first = frames / "first-faded.png"
        lime_settled = frames / "settled-lime.png"
        blank = frames / "blank-white.png"
        red = frames / "source-red.png"
        Image.new("RGB", (64, 64), (0, 255, 0)).save(lime_first)
        Image.new("RGB", (64, 64), (15, 164, 13)).save(faded_first)
        Image.new("RGB", (64, 64), (0, 255, 0)).save(lime_settled)
        Image.new("RGB", (64, 64), (255, 255, 255)).save(blank)
        Image.new("RGB", (64, 64), (255, 0, 0)).save(red)

        attempt = {
            "warmup": False,
            "measured_index": 0,
            "key_to_image_ms": 60.0,
            "key_timestamp": SPACE_KEY_TIMESTAMP,
            "image_status": 1,
            "image_source": "file:///fixture/cached.png",
            "cached_source": "file:///fixture/cached.png",
            "first_cached": True,
            "cached_kind": "image",
            "cached_source_match": True,
            "selection_method": "mouse",
            "first_pixel": [0, 255, 0],
            "first_sample_x": 10,
            "first_sample_y": 10,
            "first_frame_shot": str(lime_first),
            "settled_pixel": [0, 255, 0],
            "settled_color": "cached-lime",
            "settled_sample_x": 10,
            "settled_sample_y": 10,
            "settled_frame_shot": str(lime_settled),
            "cached_color": True,
            "settle_ms": 1.0,
        }
        data = {
            "mode": "space",
            "rows": 1,
            "target_attempts": 1,
            "measured_attempts": 1,
            "timed_out": False,
            "selection_method": "mouse",
            "selected_index": 0,
            "attempts": [attempt],
        }

        baseline = space_oracle_rows(data, 1)
        baseline_ok = all(baseline.get(name) == "PASS" for name in expected_names)
        report.check(
            "REQ-THM-071", "negative-control-cached-preview-baseline",
            baseline_ok,
            ("synthetic report at exactly 60.000 ms with cached-source match and "
             "independently saved lime first/settled frames passes all three checks")
            if baseline_ok else f"baseline statuses={baseline}",
        )

        faded = copy.deepcopy(data)
        faded["attempts"][0]["first_pixel"] = [15, 164, 13]
        faded["attempts"][0]["first_frame_shot"] = str(faded_first)
        rows = space_oracle_rows(faded, 1)
        faded_ok = all(rows.get(name) == "PASS" for name in expected_names)
        report.check(
            "REQ-THM-071", "positive-control-faded-first-frame-accepted", faded_ok,
            ("a saved first frame showing cached green at popup fade opacity "
             "[15, 164, 13] is accepted while the settled frame remains strict lime")
            if faded_ok else f"faded statuses={rows}",
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["key_to_image_ms"] = 61.0
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(latency_name) == "PASS"
              and rows.get(latency_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-61ms-rejected", ok,
            ("the strict <=60 ms oracle accepts 60.000 ms and rejects a 61.000 ms "
             "open on the cached preview frame")
            if ok else
            (f"baseline_latency={baseline.get(latency_name)}, "
             f"mutated_latency={rows.get(latency_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["key_to_image_ms"] = 60.000001
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(latency_name) == "PASS"
              and rows.get(latency_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-just-over-60ms-rejected", ok,
            ("the threshold is still strictly <=60 ms: 60.000 ms passes and "
             "60.000001 ms is rejected")
            if ok else
            (f"baseline_latency={baseline.get(latency_name)}, "
             f"mutated_latency={rows.get(latency_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["image_source"] = "file:///fixture/decoded-source.png"
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(complete_name) == "PASS"
              and rows.get(complete_name) == "FAIL")
        report.check(
            "REQ-THM-071", "negative-control-cached-source-mismatch-rejected", ok,
            ("image.source differing from cachedPreview.imageSource is rejected "
             "instead of being measured as a cached preview")
            if ok else
            (f"baseline_completeness={baseline.get(complete_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["first_cached"] = False
        bad["attempts"][0]["first_pixel"] = [255, 255, 255]
        bad["attempts"][0]["first_frame_shot"] = str(blank)
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(complete_name) == "PASS"
              and rows.get(complete_name) == "FAIL")
        report.check(
            "REQ-THM-071", "negative-control-blank-first-frame-rejected", ok,
            ("a blank first frame with no cached-image pixels is rejected as an "
             "incomplete measurement")
            if ok else
            (f"baseline_completeness={baseline.get(complete_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["settled_frame_shot"] = str(blank)
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(colour_name) == "PASS"
              and rows.get(colour_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-blank-settled-frame-rejected", ok,
            ("a blank saved settled frame fails the independent pixel check even "
             "though the probe still reports cached lime and cached_color=true")
            if ok else
            (f"baseline_colour={baseline.get(colour_name)}, "
             f"mutated_colour={rows.get(colour_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0].pop("settled_frame_shot", None)
        bad["attempts"][0]["first_frame_shot"] = str(blank)
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(colour_name) == "PASS"
              and rows.get(colour_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-blank-first-screenshot-rejected", ok,
            ("with only first-frame evidence, a blank saved screenshot fails the "
             "cached-pixel check even though first_pixel still claims lime")
            if ok else
            (f"baseline_colour={baseline.get(colour_name)}, "
             f"mutated_colour={rows.get(colour_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["first_frame_shot"] = str(blank)
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(colour_name) == "PASS"
              and rows.get(colour_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-contradicted-first-frame-not-hidden-by-settled", ok,
            ("a blank saved first frame still fails the independent screenshot check "
             "when a valid lime settled frame is also saved")
            if ok else
            (f"baseline_colour={baseline.get(colour_name)}, "
             f"mutated_colour={rows.get(colour_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0]["settled_pixel"] = [255, 0, 0]
        bad["attempts"][0]["settled_color"] = "source-red"
        bad["attempts"][0]["cached_color"] = False
        bad["attempts"][0]["settled_frame_shot"] = str(red)
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(colour_name) == "PASS"
              and rows.get(colour_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-red-settled-frame-rejected", ok,
            ("a decoded source-red settled frame is rejected instead of counting "
             "as cached preview pixels")
            if ok else
            (f"baseline_colour={baseline.get(colour_name)}, "
             f"mutated_colour={rows.get(colour_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        bad = copy.deepcopy(data)
        bad["attempts"][0].pop("settled_frame_shot", None)
        bad["attempts"][0].pop("first_frame_shot", None)
        rows = space_oracle_rows(bad, 1)
        ok = (baseline.get(colour_name) == "PASS"
              and rows.get(colour_name) == "FAIL"
              and rows.get(complete_name) == "PASS")
        report.check(
            "REQ-THM-071", "negative-control-missing-frame-screenshot-rejected", ok,
            ("a cached-color claim without any saved first/settled frame "
             "screenshot is rejected")
            if ok else
            (f"baseline_colour={baseline.get(colour_name)}, "
             f"mutated_colour={rows.get(colour_name)}, "
             f"mutated_completeness={rows.get(complete_name)}"),
        )

        notification_name = "thumbnail-model-notification-batches"
        notifications = {
            "mode": "grid",
            "intervals_us": [1_000_000, 1_000_000, 1_000_000],
            "qualified": [True, True, True],
            "moved": [True, True, True],
            "visible_items": [100, 100, 100],
            "ready_items": [100, 100, 100],
            "new_ready": [1, 1, 1],
            "model_candidate_counts": [1, 1, 1],
            "model_all_counts": [1, 1, 1],
            "model_signal_names": {"thumbnailsBatchChanged": 3},
            "ready_events": 3,
            "qualified_frames": 3,
            "target_frames": 3,
            "visible_min": 100,
            "ready_min": 100,
            "color_check": {},
            "screenshot": "",
            "timed_out": False,
            "model_attached": True,
            "switched": True,
            "switch_tries": 1,
            "switch_focus_forced": False,
            "scroll_range": 1000.0,
            "frames_seen": 3,
            "error": "",
        }
        notification_baseline = grid_oracle_rows(notifications, 3)
        notification_baseline_ok = (
            notification_baseline.get(notification_name) == "PASS")
        report.check(
            "REQ-THM-029", "positive-control-batched-notifications-accepted",
            notification_baseline_ok,
            ("synthetic grid trace with 3 ready events and one candidate thumbnail "
             "notification in each of 3 frame intervals passes check_grid")
            if notification_baseline_ok else
            f"baseline statuses={notification_baseline}",
        )

        bad = copy.deepcopy(notifications)
        bad["model_candidate_counts"] = [1, 2, 1]
        bad["model_all_counts"] = [1, 2, 1]
        bad["model_signal_names"] = {"thumbnailsBatchChanged": 4}
        rows = grid_oracle_rows(bad, 3)
        ok = (notification_baseline.get(notification_name) == "PASS"
              and rows.get(notification_name) == "FAIL")
        report.check(
            "REQ-THM-029", "negative-control-double-notification-frame-rejected", ok,
            ("a frame carrying 2 thumbnail notifications is rejected even though the "
             "report total matches its candidate signal names")
            if ok else
            (f"baseline_status={notification_baseline.get(notification_name)}, "
             f"mutated_status={rows.get(notification_name)}, rows={rows}"),
        )

        bad = copy.deepcopy(notifications)
        bad["model_candidate_counts"] = [0, 0, 0]
        bad["model_all_counts"] = [0, 0, 0]
        bad["model_signal_names"] = {}
        rows = grid_oracle_rows(bad, 3)
        ok = (notification_baseline.get(notification_name) == "PASS"
              and rows.get(notification_name) == "FAIL")
        report.check(
            "REQ-THM-029", "negative-control-ready-events-without-notification-rejected",
            ok,
            ("3 ready thumbnail events with no emitted notification are rejected "
             "instead of passing vacuously")
            if ok else
            (f"baseline_status={notification_baseline.get(notification_name)}, "
             f"mutated_status={rows.get(notification_name)}, rows={rows}"),
        )

        bad = copy.deepcopy(notifications)
        bad["model_signal_names"] = {"selectionChanged": 3}
        rows = grid_oracle_rows(bad, 3)
        ok = (notification_baseline.get(notification_name) == "PASS"
              and rows.get(notification_name) == "FAIL")
        report.check(
            "REQ-THM-029", "negative-control-non-candidate-model-signals-rejected",
            ok,
            ("reported per-frame notification counts backed only by a non-candidate "
             "model signal name are rejected as thumbnail evidence")
            if ok else
            (f"baseline_status={notification_baseline.get(notification_name)}, "
             f"mutated_status={rows.get(notification_name)}, rows={rows}"),
        )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--mode", choices=["all", "space", "grid", "notifications"], default="all")
    parser.add_argument("--self-test", "--negative-controls", dest="self_test",
                        action="store_true",
                        help="run only the cached-preview and model-notification "
                             "oracle negative controls")
    parser.add_argument("--work", type=Path)
    parser.add_argument("--artifacts", type=Path,
                        default=Path(__file__).with_name("artifacts"))
    parser.add_argument("--width", type=int, default=1440)
    parser.add_argument("--height", type=int, default=1120)
    parser.add_argument("--files", type=int, default=600)
    parser.add_argument("--source-size", type=int, default=1024)
    parser.add_argument("--space-attempts", type=int, default=5)
    parser.add_argument("--grid-target-frames", type=int, default=600)
    parser.add_argument("--grid-move-px", type=int, default=8)
    parser.add_argument("--open-timeout-ms", type=int, default=3000)
    parser.add_argument("--probe-timeout-ms", type=int, default=30000)
    parser.add_argument("--grid-timeout-ms", type=int, default=60000)
    args = parser.parse_args(argv[1:])
    if args.width < 640 or args.height < 480 or args.files < 100:
        parser.error("width/height/files are below the measurement precondition")
    if args.space_attempts < 1 or args.grid_target_frames < 1:
        parser.error("attempt/frame targets must be positive")
    if args.binary is not None:
        if not args.binary.is_file() or not os.access(args.binary, os.X_OK):
            parser.error(f"binary is not an executable file: {args.binary}")
    elif not args.self_test:
        parser.error("--binary is required unless --self-test is given")

    scratch_root = args.work.resolve() if args.work else Path(__file__).with_name(".work")
    ensure_disk_dir(scratch_root)
    artifacts = args.artifacts.resolve()
    covered_ids: set[str] = set()
    if args.binary is not None:
        ensure_disk_dir(artifacts)
        if args.mode in {"all", "space"}:
            covered_ids.add("REQ-THM-071")
        if args.mode in {"all", "grid", "notifications"}:
            covered_ids.add("REQ-THM-029")
        if args.mode in {"all", "grid"}:
            covered_ids.add("REQ-THM-093")
    if args.self_test:
        covered_ids.add("REQ-THM-071")
        covered_ids.add("REQ-THM-029")
    report = Report(covered_ids)
    summary = {"binary": str(args.binary.resolve()) if args.binary else None,
               "modes": {}}

    with tempfile.TemporaryDirectory(prefix="run-", dir=scratch_root) as temp:
        work = Path(temp)
        if args.self_test:
            try:
                self_tests(work, report)
            except Exception as exc:
                detail = str(exc).replace("\r", " ").replace("\n", " ")
                report.check(
                    "REQ-THM-071", "negative-controls-run", False,
                    f"{type(exc).__name__}: {detail[:500]}",
                )
                report.check(
                    "REQ-THM-029", "negative-controls-run", False,
                    f"{type(exc).__name__}: {detail[:500]}",
                )

        if args.binary is not None:
            try:
                probe = build_probe(work)
            except Exception as exc:
                report.check("REQ-THM-029", "probe-build", False,
                             f"probe build failed: {exc}")
                report.check("REQ-THM-071", "probe-build", False,
                             f"probe build failed: {exc}")
                report.check("REQ-THM-093", "probe-build", False,
                             f"probe build failed: {exc}")
                return report.emit()

            if args.mode in {"all", "space"}:
                base = work / "space"
                prepare_fixture(base, 1, args.source_size)
                space_dir = artifacts / "space"
                space_dir.mkdir(parents=True, exist_ok=True)
                try:
                    data = run_probe(
                        args.binary, probe, base, space_dir, "space", args,
                        timeout=(args.probe_timeout_ms / 1000.0) + 60,
                    )
                    (space_dir / "report.json").write_text(
                        json.dumps(data, indent=2), encoding="utf-8")
                    summary["modes"]["space"] = {
                        "report": str(space_dir / "report.json"), "data": data}
                    check_space(report, data, args)
                except Exception as exc:
                    report.check("REQ-THM-071", "space-probe", False, str(exc))
                    summary["modes"]["space"] = {"error": str(exc)}

            if args.mode in {"all", "grid", "notifications"}:
                base = work / "grid"
                prepare_fixture(base, args.files, args.source_size)
                grid_dir = artifacts / "grid"
                grid_dir.mkdir(parents=True, exist_ok=True)
                try:
                    probe_mode = "grid" if args.mode == "notifications" else args.mode
                    data = run_probe(
                        args.binary, probe, base, grid_dir, probe_mode, args,
                        timeout=(args.grid_timeout_ms / 1000.0) + 90,
                    )
                    (grid_dir / "report.json").write_text(
                        json.dumps(data, indent=2), encoding="utf-8")
                    summary["modes"]["grid"] = {
                        "report": str(grid_dir / "report.json"), "data": data}
                    check_grid(report, data, args, grid_dir,
                               notifications_only=args.mode == "notifications")
                except Exception as exc:
                    report.check("REQ-THM-029", "grid-probe", False, str(exc))
                    report.check("REQ-THM-093", "grid-probe", False, str(exc))
                    summary["modes"]["grid"] = {"error": str(exc)}

    if args.binary is not None:
        summary["checks"] = report.rows
        (artifacts / "summary.json").write_text(
            json.dumps(summary, indent=2), encoding="utf-8")
        print(f"EVIDENCE {artifacts / 'summary.json'}", flush=True)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
