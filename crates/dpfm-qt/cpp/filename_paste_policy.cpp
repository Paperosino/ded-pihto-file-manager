#include "filename_paste_policy.h"
#include "filename_clipboard_reader.h"
#include <QClipboard>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QQuickWindow>
#include <QSignalBlocker>
#include <QtQuick/private/qquicktextinput_p_p.h>
#include <unicode/ubrk.h>
#include <unicode/utext.h>
#include <memory>
#include <optional>
#include <limits>
#include <algorithm>

namespace {
constexpr int nameByteLimit = 255; // spec13 §9.3/9.4; backend still validates actual filesystem.
struct Spelling {
    QByteArray bytes;
    // Only complete scalar/escape endpoints have a source position.
    QList<int> sourceAtByte {0};
};
std::optional<Spelling> decode(const QString& text, bool escaped, int byteLookaheadLimit = std::numeric_limits<int>::max()) {
    Spelling out;
    for (int i = 0; i < text.size();) {
        QString scalar;
        QByteArray raw;
        QChar c = text.at(i++);
        if (escaped && c == u'\\') {
            if (i == text.size()) return {};
            c = text.at(i++);
            if (c == u'\\') raw = "\\";
            else if (c == u'n') raw = "\n";
            else if (c == u'r') raw = "\r";
            else if (c == u't') raw = "\t";
            else if (c == u'x') {
                if (i + 2 > text.size()) return {};
                bool ok = false;
                const auto hex = text.mid(i, 2);
                for (QChar h : hex) if (!((h >= u'0' && h <= u'9') || (h >= u'a' && h <= u'f') || (h >= u'A' && h <= u'F'))) return {};
                const int value = hex.toInt(&ok, 16);
                if (!ok) return {};
                raw.append(char(value));
                i += 2;
            } else if (c == u'u') {
                if (i == text.size() || text.at(i++) != u'{') return {};
                const int start = i;
                while (i < text.size() && text.at(i) != u'}') ++i;
                if (i == text.size() || i == start || i - start > 6) return {};
                const auto hex = text.mid(start, i - start);
                for (QChar h : hex) if (!((h >= u'0' && h <= u'9') || (h >= u'a' && h <= u'f') || (h >= u'A' && h <= u'F'))) return {};
                bool ok = false;
                char32_t value = hex.toUInt(&ok, 16);
                if (!ok || value > 0x10ffff || (value >= 0xd800 && value <= 0xdfff)) return {};
                scalar = QString::fromUcs4(&value, 1);
                ++i;
            } else return {};
        } else {
            scalar += c;
            if (c.isHighSurrogate()) {
                if (i == text.size() || !text.at(i).isLowSurrogate()) return {};
                scalar += text.at(i++);
            } else if (c.isLowSurrogate()) return {};
        }
        if (!scalar.isEmpty()) raw = scalar.toUtf8();
        out.bytes += raw;
        for (int n = 1; n < raw.size(); ++n) out.sourceAtByte.append(-1);
        out.sourceAtByte.append(i);
        if (out.bytes.size() >= byteLookaheadLimit) break;
    }
    return out;
}
// Qt has no public begin/end edit block for TextInput. Its public cursor
// setter establishes the same native undo separator when the position changes.
// Restore every observable field value synchronously; blocked QObject signals
// hide only the net-zero cursor/selection excursion, never text edits.
template<class StillCurrent>
bool undoBoundary(QPointer<QQuickTextInput> field, StillCurrent current) {
    if (!field || !current() || field->isInputMethodComposing()) return false;
    const QString text = field->text();
    const bool readOnly = field->isReadOnly();
    const bool enabled = field->isEnabled();
    const int cursor = field->cursorPosition();
    const int start = field->selectionStart();
    const int end = field->selectionEnd();
    QSignalBlocker blocked(field);
    auto alive = [&] {
        if (!field) { blocked.dismiss(); return false; }
        return current() && field->text() == text && field->isReadOnly() == readOnly
            && field->isEnabled() == enabled && !field->isInputMethodComposing();
    };
    if (text.isEmpty()) {
        // Qt clear() on an already-empty input adds no text/history command,
        // but its native implementation still establishes an undo separator.
        field->clear();
        if (!alive()) return false;
    } else {
        int neighbor = cursor > 0 ? cursor - 1 : 1;
        if (cursor > 0 && text.at(neighbor).isLowSurrogate()) --neighbor;
        if (cursor == 0 && text.at(0).isHighSurrogate()) ++neighbor;
        field->setCursorPosition(neighbor);
        if (!alive() || field->cursorPosition() != neighbor) return false;
        field->setCursorPosition(cursor);
        if (!alive()) return false;
        if (start < end) {
            if (cursor == start) field->select(end, start);
            else field->select(start, end);
            if (!alive()) return false;
        }
    }
    return field->cursorPosition() == cursor
        && field->selectionStart() == start && field->selectionEnd() == end;
}

QString oneLine(QString text) {
    // A CRLF is one line break. Explicit printable byte escapes are untouched.
    text.replace(QStringLiteral("\r\n"), QStringLiteral(" "));
    for (QChar& c : text) if (c == u'\r' || c == u'\n' || c == QChar(0x85)
            || c == QChar(0x2028) || c == QChar(0x2029)) c = u' ';
    return text;
}
// An async clipboard result belongs to the visible editor. A dialog hide or
// popup close can leave a child's local visible property true, so admission,
// completion and insertion require the effective chain through the window.
bool effectivelyVisible(const QQuickTextInput* field) {
    if (!field || !field->isVisible()) return false;
    const QQuickWindow* window = field->window();
    return window && window->isVisible();
}
bool isMouseOrTouchpad(const QMouseEvent* event) {
    const auto* device = event ? event->pointingDevice() : nullptr;
    if (!device) return false;
    const auto type = device->type();
    // Match QQuickTextInput's PRIMARY semantics:
    // QQuickDeliveryAgentPrivate::isEventFromMouseOrTouchpad accepts exactly
    // Mouse and TouchPad. TouchScreen and stylus events can be synthesized as
    // QMouseEvents, but Qt keeps their real device type in pointingDevice() and
    // does not copy/paste PRIMARY for them. Intercepting those synthesized
    // releases would fabricate a PRIMARY publication or swallow their release
    // handling, so only the two Qt-proven pointer devices are intercepted.
    return type == QInputDevice::DeviceType::Mouse
        || type == QInputDevice::DeviceType::TouchPad;
}
}
namespace hics {
FilenamePastePolicy::FilenamePastePolicy(QObject* parent)
    : QObject(parent), m_reader(std::make_unique<FilenameClipboardReader>()) {}
FilenamePastePolicy::~FilenamePastePolicy() = default;
void FilenamePastePolicy::setReadError(const QString& errorCode) {
    if (m_readError == errorCode) return;
    m_readError = errorCode;
    emit readErrorChanged();
}
void FilenamePastePolicy::setPasteRejected(bool rejected) {
    if (m_pasteRejected == rejected) return;
    m_pasteRejected = rejected;
    emit pasteRejectedChanged();
}
void FilenamePastePolicy::rejectPaste() {
    QPointer<FilenamePastePolicy> self(this);
    setPasteRejected(true);
    if (self) emit self->rejected();
}
void FilenamePastePolicy::invalidateScope() {
    QPointer<FilenamePastePolicy> self(this);
    ++m_scopeEpoch;
    m_reader->cancel();
    // Scope changes (typing, focus/visibility, target/mode changes and a
    // superseding paste) end the previous failure message. A marker that
    // outlived its field would keep showing on an unrelated draft. Property
    // handlers may themselves destroy the policy, so re-check after each emit.
    setReadError({});
    if (!self) return;
    setPasteRejected(false);
    if (!self) return;
    if (m_busy || m_confirmationHold) {
        // Cancel the read immediately without enabling confirmation midway
        // through the press that cancelled it, before Qt target admission.
        m_confirmationHold = true;
        const auto generation = ++m_confirmationGeneration;
        QMetaObject::invokeMethod(this, [this, generation] {
            if (m_confirmationGeneration != generation) return;
            m_confirmationHold = false;
            if (!m_busy) emit busyChanged();
        }, Qt::QueuedConnection);
    }
    if (m_busy) { m_busy = false;emit busyChanged(); }
}
void FilenamePastePolicy::copy() {
    QPointer<QQuickTextInput> field = m_target;
    if (!field || !effectivelyVisible(field) || !field->isEnabled() || field->echoMode() != QQuickTextInput::Normal
            || field->selectionStart() >= field->selectionEnd() || field->selectedText().isEmpty()) return;
    FilenameClipboardReader::publishText(field->selectedText());
}
void FilenamePastePolicy::cut() {
    QPointer<FilenamePastePolicy> self(this);
    QPointer<QQuickTextInput> field = m_target;
    if (!field || !effectivelyVisible(field) || m_blocked || m_busy || !field->isEnabled() || field->isReadOnly()
            || field->echoMode() != QQuickTextInput::Normal
            || field->isInputMethodComposing() || field->selectionStart() >= field->selectionEnd() || field->selectedText().isEmpty()) return;
    const auto scope = m_scopeEpoch;
    const auto edit = m_editEpoch;
    copy();
    if (self && field && m_target == field && effectivelyVisible(field) && m_scopeEpoch == scope && m_editEpoch == edit
            && !m_blocked && !m_busy && field->isEnabled() && !field->isReadOnly()
            && !field->isInputMethodComposing() && field->echoMode() == QQuickTextInput::Normal)
        QQuickTextInputPrivate::get(field)->del();
}
void FilenamePastePolicy::setTarget(QQuickTextInput* target) {
    if (m_target == target) return;
    QPointer<FilenamePastePolicy> self(this);
    QPointer<QQuickTextInput> desiredTarget(target);
    const auto requestEpoch = m_scopeEpoch + 1;
    invalidateScope();
    if (!self || m_scopeEpoch != requestEpoch || (target && !desiredTarget)) return;
    if (m_target) {
        m_target->removeEventFilter(this);
        disconnect(m_target, nullptr, this, nullptr);
    }
    m_target = desiredTarget;
    if (m_target) {
        m_target->installEventFilter(this);
        auto edited = [this] {
            QPointer<FilenamePastePolicy> self(this);
            ++m_editEpoch;
            if (m_busy) { invalidateScope(); return; }
            // Editing or moving the caret dismisses the last paste result.
            setReadError({});
            if (!self) return;
            setPasteRejected(false);
        };
        auto scopeChanged = [this] { invalidateScope(); };
        connect(m_target, &QQuickTextInput::textChanged, this, edited);
        connect(m_target, &QQuickTextInput::cursorPositionChanged, this, edited);
        connect(m_target, &QQuickTextInput::selectedTextChanged, this, edited);
        connect(m_target, &QQuickTextInput::readOnlyChanged, this, scopeChanged);
        connect(m_target, &QQuickTextInput::inputMethodComposingChanged, this, scopeChanged);
        connect(m_target, &QQuickItem::enabledChanged, this, scopeChanged);
        // A pending read belongs to the visible editor. Closing a dialog hides
        // its fields without necessarily changing focus or selection, so cancel
        // there instead of letting a late callback mutate hidden content.
        connect(m_target, &QQuickItem::visibleChanged, this, [this] {
            if (m_target && (!m_target->isVisible() || !m_target->window() || !m_target->window()->isVisible()))
                invalidateScope();
        });
        connect(m_target, &QQuickItem::windowChanged, this, scopeChanged);
        connect(m_target, &QObject::destroyed, this, scopeChanged);
    }
    emit targetChanged();
}
bool FilenamePastePolicy::eventFilter(QObject* watched, QEvent* event) {
    if (watched != m_target) return false;
    // Both filename and plain-text fields route clipboard copy/cut/paste
    // through the policy. Plain-text mode changes only the insertion grammar;
    // it must not fall back to Qt's synchronous foreign QMimeData read.
    if (event->type() == QEvent::KeyPress && static_cast<QKeyEvent*>(event)->matches(QKeySequence::Copy)) {
        copy();return true;
    }
    if (event->type() == QEvent::KeyPress && static_cast<QKeyEvent*>(event)->matches(QKeySequence::Cut)) {
        cut();return true;
    }
    if (event->type() == QEvent::KeyPress && static_cast<QKeyEvent*>(event)->matches(QKeySequence::Paste)) {
        paste();
        return true;
    }
    // Actual edits/cursor changes cancel through input signals. Modifiers and
    // confirmation keys must leave a pending read visible to QML admission.
    if (m_busy && (event->type() == QEvent::MouseButtonPress
            || event->type() == QEvent::FocusOut)) {
        QPointer<FilenamePastePolicy> self(this);
        invalidateScope();
        if (!self) return true;
    }
    if (event->type() == QEvent::MouseButtonRelease
            && static_cast<QMouseEvent*>(event)->button() == Qt::LeftButton
            && isMouseOrTouchpad(static_cast<const QMouseEvent*>(event))
            && QGuiApplication::clipboard()->supportsSelection()) {
        // Keep Qt's release/grab cleanup, replacing only its untracked PRIMARY
        // publication with the same selected text plus immutable provenance.
        auto* mouse = static_cast<QMouseEvent*>(event);
        QMouseEvent cleanup(QEvent::MouseButtonRelease, mouse->position(),
            mouse->scenePosition(), mouse->globalPosition(), Qt::NoButton,
            mouse->buttons(), mouse->modifiers(), mouse->pointingDevice());
        QPointer<FilenamePastePolicy> self(this);
        QPointer<QQuickTextInput> field = m_target;
        const auto scope = m_scopeEpoch;
        QCoreApplication::sendEvent(field, &cleanup);
        if (self && field && m_target == field && m_scopeEpoch == scope && effectivelyVisible(field)
                && field->echoMode() == QQuickTextInput::Normal
                && field->selectionStart() < field->selectionEnd() && !field->selectedText().isEmpty())
            FilenameClipboardReader::publishText(field->selectedText(), true);
        return true;
    }
    if (event->type() == QEvent::MouseButtonRelease
            && static_cast<QMouseEvent*>(event)->button() == Qt::MiddleButton
            && isMouseOrTouchpad(static_cast<const QMouseEvent*>(event))
            && QGuiApplication::clipboard()->supportsSelection()) {
        // Let Qt finish its press/grab lifecycle, but remove the middle-button
        // discriminator so this release cannot perform the unfiltered paste.
        // No private drag-state fields are read or changed.
        auto* mouse = static_cast<QMouseEvent*>(event);
        QMouseEvent cleanup(QEvent::MouseButtonRelease, mouse->position(),
            mouse->scenePosition(), mouse->globalPosition(), Qt::NoButton,
            mouse->buttons(), mouse->modifiers(), mouse->pointingDevice());
        QPointer<FilenamePastePolicy> self(this);
        QPointer<QQuickTextInput> field = m_target;
        const bool composing = field->isInputMethodComposing();
        const quint64 scopeEpoch = m_scopeEpoch;
        QCoreApplication::sendEvent(field, &cleanup);
        if (!self || !field || m_target != field || m_scopeEpoch != scopeEpoch) return true;
        // Native TextInput moves its cursor on press, then deselects before
        // PRIMARY insertion on release. Do not replace the old selected range.
        if (!composing && !m_blocked && m_target->isEnabled() && !m_target->isReadOnly()
                && !m_target->isInputMethodComposing()) {
            paste(true);
        }
        return true;
    }
    return false;
}
void FilenamePastePolicy::paste(bool primary) {
    QPointer<FilenamePastePolicy> self(this);
    const auto requestEpoch = m_scopeEpoch + 1;
    invalidateScope(); // A newer reentrant paste supersedes this request.
    if (!self || m_scopeEpoch != requestEpoch) return;
    QPointer<QQuickTextInput> field = m_target;
    if (!field || !effectivelyVisible(field) || m_blocked || !field->isEnabled() || field->isReadOnly()
            || field->isInputMethodComposing()) return;
    // Clipboard providers may lazily compute text, dispatch events, delete the
    // editor or reuse it for another file. Snapshot before entering that code.
    const quint64 scopeEpoch = m_scopeEpoch;
    const quint64 editEpoch = m_editEpoch;
    const double inputRevision = m_inputRevision;
    const bool escaped = m_escaped;
    const bool plainText = m_plainText;
    const QString current = field->text();
    const int savedCursor = field->cursorPosition();
    const int savedStart = field->selectionStart();
    const int savedEnd = field->selectionEnd();
    auto valid = [=](quint64 expectedEditEpoch, bool deselected = false) {
        if (!self || !field || !effectivelyVisible(field)) return false;
        return self->m_target == field && self->m_scopeEpoch == scopeEpoch
            && self->m_editEpoch == expectedEditEpoch && self->m_inputRevision == inputRevision
            && self->m_escaped == escaped && self->m_plainText == plainText && !self->m_blocked
            && field->isEnabled() && !field->isReadOnly() && !field->isInputMethodComposing()
            && field->text() == current && field->cursorPosition() == savedCursor
            && (deselected ? field->selectionStart() == field->selectionEnd()
                : field->selectionStart() == savedStart && field->selectionEnd() == savedEnd);
    };
    auto* clipboard = QGuiApplication::clipboard();
    if (primary && !clipboard->supportsSelection()) return;
    m_busy = true;
    emit busyChanged();
    if (!self || !valid(editEpoch)) return;
    m_reader->read(primary, [=](const QString& original, bool sourceTruncated, const QString& error) {
        if (!self || self->m_scopeEpoch != scopeEpoch) return;
        // A hide between admission and completion (including a parent dialog
        // hide that leaves the local visible property true) cancels the result.
        if (!effectivelyVisible(field)) { self->invalidateScope(); return; }
        self->m_busy = false;
        emit self->busyChanged();
        if (!valid(editEpoch)) return;
        if (!error.isEmpty()) {
            self->setReadError(error);
            if (!self) return;
            emit self->readFailed(error);
            return;
        }
        if (original.isEmpty()) return;
        const int start = !primary && field->selectionStart() < field->selectionEnd() ? field->selectionStart() : field->cursorPosition();
        const int end = !primary && field->selectionStart() < field->selectionEnd() ? field->selectionEnd() : start;
        auto apply = [&](const QString& value, bool truncated, bool normalized) {
            // Recheck at the mutation boundary, including callbacks from intentional
            // PRIMARY deselection. Matching Qt emits one selectedTextChanged when a
            // nonempty selection is cleared; any extra input signal invalidates it.
            if (!valid(editEpoch)) return;
            if (primary) {
                const quint64 expected = editEpoch + (savedStart < savedEnd ? 1 : 0);
                field->deselect();
                if (!valid(expected, true)) return;
            }
            const quint64 insertionEditEpoch = m_editEpoch;
            auto scopeCurrent = [&](quint64 expectedEditEpoch) {
                return self && field && effectivelyVisible(field) && self->m_target == field && self->m_scopeEpoch == scopeEpoch
                    && self->m_editEpoch == expectedEditEpoch && self->m_inputRevision == inputRevision
                    && self->m_escaped == escaped && self->m_plainText == plainText && !self->m_blocked;
            };
            if (!undoBoundary(field, [&] { return scopeCurrent(insertionEditEpoch); })) return;
            if (!valid(insertionEditEpoch, primary)) return;
            // insert(QString) is C++ public in the version-matched SDK; separate()
            // is private and is never called by this adapter.
            const QString expectedText = current.left(start) + value + current.mid(end);
            QQuickTextInputPrivate::get(field)->insert(value);
            if (!self || !field || !scopeCurrent(m_editEpoch) || field->text() != expectedText
                    || field->cursorPosition() != start + value.size()) return;
            const quint64 completedEditEpoch = m_editEpoch;
            if (!undoBoundary(field, [&] { return scopeCurrent(completedEditEpoch); })) return;
            if (truncated) field->select(start, start + value.size());
            if (self) self->setReadError({});
            if (!self) return;
            self->setPasteRejected(false);
            if (self && (truncated || normalized)) emit adjusted(truncated);
        };
        if (plainText) {
            // Generic text fields insert the bounded clipboard text verbatim:
            // no filename byte budget, escape grammar or line folding applies.
            // A truncated prefix is refused instead of silently pasting a
            // different address/filter/search string.
            if (sourceTruncated) { self->rejectPaste(); return; }
            apply(original, false, false);
            return;
        }
        // Editing a hex nibble inside an existing escape is valid when the complete
        // proposed spelling decodes and fits. The fragments need not decode alone.
        // Bound this fast path by the maximum possible 255-byte escaped spelling.
        constexpr int sourceProbeLimit = (nameByteLimit + 8) * 10 + 2;
        if (!sourceTruncated && original.size() <= sourceProbeLimit) {
            const QString normalized = oneLine(original);
            const auto proposal = decode(current.left(start) + normalized + current.mid(end), escaped);
            if (proposal && proposal->bytes.size() <= nameByteLimit) {
                apply(normalized, false, normalized != original);
                return;
            }
        }
        const auto whole = decode(current, escaped);
        if (!whole || !whole->sourceAtByte.contains(start) || !whole->sourceAtByte.contains(end)) { self->rejectPaste(); return; }
        const auto before = decode(current.left(start), escaped);
        const auto after = decode(current.mid(end), escaped);
        if (!before || !after) { self->rejectPaste(); return; }
        const int available = nameByteLimit - before->bytes.size() - after->bytes.size();
        if (available < 0) { emit adjusted(true); return; }
        // The transport supplies only a bounded prefix. A source escape consumes
        // at most ten UTF-16 units per decoded byte;
        // eight extra bytes cover a full UTF-8 scalar beyond the candidate cutoff.
        // Grapheme boundaries before that scalar do not depend on later clipboard
        // text, even for arbitrarily long combining/ZWJ clusters.
        const int lookahead = std::max(0, available) + 8;
        const QString prefix = original.left(lookahead * 10 + 2);
        const QString inserted = oneLine(prefix);
        const auto payload = decode(inserted, escaped, lookahead);
        if (!payload) { self->rejectPaste(); return; }
        int sourceEnd = payload->sourceAtByte.last();
        const bool truncated = payload->bytes.size() > available || prefix.size() < original.size() || sourceTruncated;
        if (truncated) {
            sourceEnd = 0;
            UErrorCode error = U_ZERO_ERROR;
            std::unique_ptr<UBreakIterator, decltype(&ubrk_close)> breaks(ubrk_open(UBRK_CHARACTER, "root", nullptr, 0, &error), ubrk_close);
            // Grapheme boundaries depend on retained context: leading ZWJ can
            // extend a preceding emoji, and regional-indicator pairing depends on
            // the preceding run's parity. Available >= 0 bounds retained context
            // to 255 bytes; payload has only the bounded lookahead above.
            const QByteArray context = before->bytes + payload->bytes + after->bytes;
            const int insertionOffset = before->bytes.size();
            UText text = UTEXT_INITIALIZER;
            utext_openUTF8(&text, context.constData(), context.size(), &error);
            if (U_SUCCESS(error)) ubrk_setUText(breaks.get(), &text, &error);
            if (U_SUCCESS(error)) for (int boundary = ubrk_first(breaks.get()); boundary != UBRK_DONE && boundary <= insertionOffset + available; boundary = ubrk_next(breaks.get())) {
                const int payloadBoundary = boundary - insertionOffset;
                if (payloadBoundary >= 0 && payloadBoundary < payload->sourceAtByte.size()
                        && payload->sourceAtByte.at(payloadBoundary) >= 0)
                    sourceEnd = payload->sourceAtByte.at(payloadBoundary);
            }
            utext_close(&text);
            if (U_FAILURE(error)) { self->rejectPaste(); return; }
        }
        if (sourceEnd == 0) { emit adjusted(truncated); return; }
        // Oversize insertion can only be clipped at complete original tokens.
        apply(inserted.left(sourceEnd), truncated, original != inserted);
    });
}
}
