#include "filename_paste_policy.h"
#include <QClipboard>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QMouseEvent>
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
QString oneLine(QString text) {
    // A CRLF is one line break. Explicit printable byte escapes are untouched.
    text.replace(QStringLiteral("\r\n"), QStringLiteral(" "));
    for (QChar& c : text) if (c == u'\r' || c == u'\n' || c == QChar(0x85)
            || c == QChar(0x2028) || c == QChar(0x2029)) c = u' ';
    return text;
}
}
namespace hics {
void FilenamePastePolicy::setTarget(QQuickTextInput* target) {
    if (m_target == target) return;
    if (m_target) m_target->removeEventFilter(this);
    m_target = target;
    if (m_target) m_target->installEventFilter(this);
    emit targetChanged();
}
bool FilenamePastePolicy::eventFilter(QObject* watched, QEvent* event) {
    if (watched != m_target) return false;
    if (event->type() == QEvent::KeyPress && static_cast<QKeyEvent*>(event)->matches(QKeySequence::Paste)) {
        paste();
        return true;
    }
    if (event->type() == QEvent::MouseButtonRelease
            && static_cast<QMouseEvent*>(event)->button() == Qt::MiddleButton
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
        QCoreApplication::sendEvent(field, &cleanup);
        if (!self || !field) return true;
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
    QPointer<QQuickTextInput> field = m_target;
    if (!field || m_blocked || !field->isEnabled() || field->isReadOnly()
            || field->isInputMethodComposing()) return;
    auto* clipboard = QGuiApplication::clipboard();
    if (primary && !clipboard->supportsSelection()) return;
    const QString original = clipboard->text(primary ? QClipboard::Selection : QClipboard::Clipboard);
    if (original.isEmpty()) return;
    const QString current = field->text();
    const int start = !primary && field->selectionStart() < field->selectionEnd() ? field->selectionStart() : field->cursorPosition();
    const int end = !primary && field->selectionStart() < field->selectionEnd() ? field->selectionEnd() : start;
    auto apply = [&](const QString& value, bool truncated, bool normalized) {
        // Qt's own paste undo transaction; no post-edit setText normalization.
        if (primary) field->deselect();
        if (!self || !field) return;
        auto* control = QQuickTextInputPrivate::get(field);
        control->separate();
        control->insert(value);
        if (!self || !field) return;
        QQuickTextInputPrivate::get(field)->separate();
        if (truncated) field->select(start, start + value.size());
        if (self && (truncated || normalized)) emit adjusted(truncated);
    };
    // Editing a hex nibble inside an existing escape is valid when the complete
    // proposed spelling decodes and fits. The fragments need not decode alone.
    // Bound this fast path by the maximum possible 255-byte escaped spelling.
    constexpr int sourceProbeLimit = (nameByteLimit + 8) * 10 + 2;
    if (original.size() <= sourceProbeLimit) {
        const QString normalized = oneLine(original);
        const auto proposal = decode(current.left(start) + normalized + current.mid(end), m_escaped);
        if (proposal && proposal->bytes.size() <= nameByteLimit) {
            apply(normalized, false, normalized != original);
            return;
        }
    }
    const auto whole = decode(current, m_escaped);
    if (!whole || !whole->sourceAtByte.contains(start) || !whole->sourceAtByte.contains(end)) { emit rejected(); return; }
    const auto before = decode(current.left(start), m_escaped);
    const auto after = decode(current.mid(end), m_escaped);
    if (!before || !after) { emit rejected(); return; }
    const int available = nameByteLimit - before->bytes.size() - after->bytes.size();
    if (available < 0) { emit adjusted(true); return; }
    // Qt owns the clipboard QString. Never make an additional unbounded UTF-8
    // copy. A source escape consumes at most ten UTF-16 units per decoded byte;
    // eight extra bytes cover a full UTF-8 scalar beyond the candidate cutoff.
    // Grapheme boundaries before that scalar do not depend on later clipboard
    // text, even for arbitrarily long combining/ZWJ clusters.
    const int lookahead = std::max(0, available) + 8;
    const QString prefix = original.left(lookahead * 10 + 2);
    const QString inserted = oneLine(prefix);
    const auto payload = decode(inserted, m_escaped, lookahead);
    if (!payload) { emit rejected(); return; }
    int sourceEnd = payload->sourceAtByte.last();
    const bool truncated = payload->bytes.size() > available || prefix.size() < original.size();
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
        if (U_FAILURE(error)) { emit rejected(); return; }
    }
    if (sourceEnd == 0) { emit adjusted(truncated); return; }
    // Oversize insertion can only be clipped at complete original tokens.
    apply(inserted.left(sourceEnd), truncated, original != inserted);
}
}
