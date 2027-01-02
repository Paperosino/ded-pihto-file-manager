#include "filename_paste_policy.h"
#include "filename_clipboard_reader.h"
#include <QGuiApplication>
#include <QClipboard>
#include <QInputMethodEvent>
#include <QKeyEvent>
#include <QMimeData>
#include <functional>
#include <QQuickWindow>
#include <QTest>
#include <QSignalSpy>
#include <QAccessible>
#include <QtQuick/private/qquickaccessibleattached_p.h>
#include <cstdio>
#include <cstdlib>

class LazyMimeData : public QMimeData {
public:
    explicit LazyMimeData(std::function<void()> callback) : hook(std::move(callback)) {}
    QStringList formats() const override { return {QStringLiteral("text/plain")}; }
    mutable bool armed = false;
    mutable bool fired = false;
protected:
    QVariant retrieveData(const QString& mimeType, QMetaType) const override {
        if (!mimeType.startsWith("text/plain")) return {};
        if (armed && !fired) { fired = true; hook(); }
        return QStringLiteral("injected");
    }
private:
    std::function<void()> hook;
};

static void reportField(const char* stage, const QQuickTextInput& field) {
    std::printf("OBSERVED %s: textUtf8=%s cursor=%d range=%d..%d selectedUtf8=%s undo=%d redo=%d\n",
        stage, field.text().toUtf8().toHex().constData(), field.cursorPosition(),
        field.selectionStart(), field.selectionEnd(), field.selectedText().toUtf8().toHex().constData(),
        field.canUndo(), field.canRedo());
}
static QList<int> accessibilityCursors;
static void recordAccessibility(QAccessibleEvent* event) {
    if (event->type() == QAccessible::TextCaretMoved)
        accessibilityCursors.append(static_cast<QAccessibleTextCursorEvent*>(event)->cursorPosition());
}

static void check(bool condition, const char* label) {
    if (!condition) { std::fprintf(stderr, "FAIL %s\n", label); std::exit(1); }
    std::fprintf(stdout, "PASS %s\n", label);
}
int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    std::printf("SDK=%s runtime=%s platform=%s\n", QT_VERSION_STR, qVersion(), qPrintable(QGuiApplication::platformName()));
    QQuickWindow window;
    QQuickTextInput field(window.contentItem());
    field.setWidth(600); field.setHeight(60);
    window.resize(640, 120); window.show(); QCoreApplication::processEvents(); field.forceActiveFocus();
    auto* clip = QGuiApplication::clipboard();
    field.setText("pre"); field.selectAll(); clip->setText("a\r\nb\nc\rd\u2028e\u2029f");
    field.paste();
    check(field.text() == QStringLiteral("a\r\nb\nc\rd\u2028e\u2029f"), "native baseline preserves line breaks in text (display is not storage)");
    field.setText(""); clip->setText(QString(260, u'a')); field.paste();
    check(field.text().size() == 260, "native negative oracle does not enforce filename byte budget");
    if (app.arguments().contains("--native-only")) return 0;
    hics::FilenamePastePolicy policy;
    policy.setTarget(&field);
    auto settle = [&] {
        check(QTest::qWaitFor([&] { return !policy.busy(); }, 6000), "async paste finishes within deadline");
        QCoreApplication::processEvents();
    };
    auto paste = [&](QString initial, int start, int end, QString payload, QString expected, bool escaped = false) {
        field.setText(initial); field.select(start, end);
        policy.setProperty("escaped", escaped); hics::FilenameClipboardReader::publishText(payload); policy.paste(); settle();
        check(field.text() == expected, "paste exact text");
        if (expected != initial) {
            field.undo(); check(field.text() == initial, "one native undo restores exact initial name");
            field.redo(); check(field.text() == expected, "one native redo restores exact pasted name");
        }
    };
    paste("old.txt", 0, 3, "a\r\nb\nc\rd\u2028e\u2029f", "a b c d e f.txt");
    paste(".txt", 0, 0, QString(1000000, u'a'), QString(251, u'a') + ".txt");
    paste(".txt", 0, 0, QString(249, u'a') + QString::fromUtf8("é"), QString(249, u'a') + ".txt");
    paste(".txt", 0, 0, QString(240, u'a') + QString::fromUtf8("👨‍👩‍👧"), QString(240, u'a') + ".txt");
    const QString woman = QString::fromUtf8("👩");
    const QString girl = QString::fromUtf8("👧");
    const QString regionalU = QString::fromUtf8("🇺");
    const QString regionalS = QString::fromUtf8("🇸");
    const QString regionalC = QString::fromUtf8("🇨");
    // Negative: payload-only segmentation would insert a dangling ZWJ here.
    paste(woman + QString(248, u'a'), 2, 2, QString(QChar(0x200d)) + girl,
        woman + QString(248, u'a'));
    // Positive: payload-only segmentation would reject the first incoming RI,
    // although retained U + incoming S forms one complete flag cluster.
    paste(regionalU + QString(247, u'a'), 2, 2, regionalS + regionalC,
        regionalU + regionalS + QString(247, u'a'));
    paste("a.txt", 0, 1, QString(260, u'я'), QString(125, u'я') + ".txt");
    paste("\\xFF.txt", 0, 4, QString(252, u'a') + "\\xFE", QString(251, u'a') + ".txt", true);
    paste("\\xFF.txt", 0, 4, "\\n\\\\\\xFE", "\\n\\\\\\xFE.txt", true);
    paste("\\xFF.txt", 2, 4, "01", "\\x01.txt", true);
    paste("\\xFF.txt", 2, 3, "0", "\\x0F.txt", true);
    paste("\\xFF.txt", 1, 4, "a", "\\xFF.txt", true);
    paste("\\xFF.txt", 0, 1, "a", "axFF.txt", true);
    paste("\\xFF.txt", 0, 4, "\\xF", "\\xFF.txt", true);
    paste(".txt", 0, 0, QString(250, u'a') + "\\u{301}", QString(249, u'a') + ".txt", true);
    field.setText("\\xFF.txt"); field.select(1, 2); hics::FilenameClipboardReader::publishText("a"); policy.paste(); settle();
    check(field.text() == "\\xFF.txt" && field.selectionStart() == 1 && field.selectionEnd() == 2,
        "invalid partial escape selection remains intact");
    policy.setProperty("escaped", false);
    field.setText("old"); field.selectAll(); hics::FilenameClipboardReader::publishText("new\nname");
    QTest::keyClick(&window, Qt::Key_V, Qt::ControlModifier); settle();
    check(field.text() == "new name", "Ctrl+V routes through policy");
    field.undo(); check(field.text() == "old", "Ctrl+V native undo");
    field.selectAll();
    // Record the SDK's known repeat-SelectAll-after-Undo cache behavior before
    // using the same deselect/selectAll recovery as NewFolderEditor.
    std::printf("OBSERVED after Undo then raw selectAll: cursor=%d range=%d..%d selectedUtf8=%s\n",
        field.cursorPosition(), field.selectionStart(), field.selectionEnd(),
        field.selectedText().toUtf8().toHex().constData());
    QKeyEvent shiftInsert(QEvent::KeyPress, Qt::Key_Insert, Qt::ShiftModifier);
    std::printf("OBSERVED Shift+Insert matches StandardKey.Paste=%d bindings=",
        shiftInsert.matches(QKeySequence::Paste));
    for (const auto& binding : QKeySequence::keyBindings(QKeySequence::Paste))
        std::printf(" [%s]", qPrintable(binding.toString(QKeySequence::PortableText)));
    std::puts("");
    field.deselect(); field.selectAll();
    check(field.selectionStart() == 0 && field.selectionEnd() == 3
        && field.selectedText() == "old", "Shift+Insert full selection precondition uses product recovery helper");
    QTest::keyClick(&window, Qt::Key_Insert, Qt::ShiftModifier); settle();
    if (field.text() != "new name") std::printf("OBSERVED Shift+Insert resultUtf8=%s range=%d..%d\n",
        field.text().toUtf8().toHex().constData(), field.selectionStart(), field.selectionEnd());
    check(field.text() == "new name", "Shift+Insert routes through policy");
    field.setText("o"); field.setCursorPosition(1);
    QTest::keyClick(&window, Qt::Key_A);
    hics::FilenameClipboardReader::publishText("b"); policy.paste(); settle();
    QTest::keyClick(&window, Qt::Key_C);
    check(field.text() == "oabc", "typing-paste-typing precondition");
    field.undo(); check(field.text() == "oab", "typing after paste is separate undo");
    field.undo(); check(field.text() == "oa", "paste is separate undo");
    field.undo(); check(field.text() == "o", "typing before paste retained in history");
    field.redo(); field.redo(); field.redo(); check(field.text() == "oabc", "native redo chain");
    field.setText("new name");
    field.setReadOnly(true); hics::FilenameClipboardReader::publishText("blocked"); policy.paste(); settle();
    check(field.text() == "new name", "read-only paste no-op"); field.setReadOnly(false);
    policy.setProperty("blocked", true); policy.paste(); settle(); check(field.text() == "new name", "pending paste no-op");
    policy.setProperty("blocked", false);
    QInputMethodEvent composing("preedit", {}); QCoreApplication::sendEvent(&field, &composing);
    check(field.isInputMethodComposing(), "IME precondition"); policy.paste(); settle();
    check(field.text() == "new name" && field.isInputMethodComposing(), "IME paste preserves composition");
    QInputMethodEvent cancel; QCoreApplication::sendEvent(&field, &cancel);
    field.setText(QString(255, u'a')); field.setCursorPosition(255);
    QTest::keyClick(&window, Qt::Key_B);
    check(field.text() == QString(255, u'a') + "b", "ordinary typing is not silently truncated");
    // Compare the same backward-selection case to an untouched native input,
    // not an invented requirement that Undo restore a particular active edge.
    QQuickTextInput nativeBackward(window.contentItem());
    nativeBackward.setText("old.txt"); nativeBackward.select(3, 0); hics::FilenameClipboardReader::publishText("new");
    reportField("untouched native backward selection before paste", nativeBackward);
    nativeBackward.paste(); nativeBackward.undo();
    reportField("untouched native backward paste undo", nativeBackward);
    field.setText("old.txt"); field.select(3, 0); hics::FilenameClipboardReader::publishText("new");
    reportField("policy backward selection before paste", field);
    check(field.cursorPosition() == 0 && field.selectionStart() == 0 && field.selectionEnd() == 3,
        "policy backward selection precondition");
    policy.paste(); settle(); field.undo();
    reportField("policy backward paste undo", field);
    check(field.text() == "old.txt", "policy backward paste undo restores exact text");
    check(field.cursorPosition() == nativeBackward.cursorPosition()
        && field.selectionStart() == nativeBackward.selectionStart()
        && field.selectionEnd() == nativeBackward.selectionEnd()
        && field.selectedText() == nativeBackward.selectedText(),
        "policy backward paste undo getters match untouched native Qt");
    // Empty-field boundary must retain the earlier cut command separately.
    field.setText("old"); field.selectAll(); field.cut(); hics::FilenameClipboardReader::publishText("new"); policy.paste(); settle();
    field.undo(); check(field.text().isEmpty(), "empty-field paste undo preserves prior cut command");
    field.undo(); check(field.text() == "old", "prior cut remains a separate undo operation");
    field.redo(); field.redo(); check(field.text() == "new", "empty-field cut-paste redo chain");
    // QSignalBlocker suppresses the net-zero cursor excursion's QObject signals;
    // Qt accessibility notifications are direct callbacks and are NOT silenced.
    auto* accessible = qobject_cast<QQuickAccessibleAttached*>(qmlAttachedPropertiesObject<QQuickAccessibleAttached>(&field, true));
    check(accessible != nullptr, "accessibility attached object precondition");
    accessible->setRole(QAccessible::EditableText);
    const bool accessibilityWasActive = QAccessible::isActive();
    QAccessible::setActive(true);
    const auto oldAccessibilityHandler = QAccessible::installUpdateHandler(recordAccessibility);
    field.setText("abc"); field.setCursorPosition(3); hics::FilenameClipboardReader::publishText("d");
    accessibilityCursors.clear();
    QSignalSpy cursorSignals(&field, &QQuickTextInput::cursorPositionChanged);
    policy.paste(); settle();
    check(field.text() == "abcd" && field.cursorPosition() == 4 && cursorSignals.count() == 1,
        "undo boundaries emit no transient QObject cursor signals");
    if (accessibilityCursors.isEmpty()) std::puts("SKIP accessibility cursor delivery inactive on this platform; no silence claim");
    else {
        std::fputs("OBSERVED accessibility cursor notifications:", stdout);
        for (int position : accessibilityCursors) std::printf(" %d", position);
        std::puts(" (public cursor boundary compatibility behavior)");
        check(accessibilityCursors.last() == 4, "final accessibility caret agrees with final field cursor");
    }
    QAccessible::installUpdateHandler(oldAccessibilityHandler);
    QAccessible::setActive(accessibilityWasActive);
    // A lazy arbitrary provider is never retrieved on the GUI thread.
    bool foreignHook = false;
    auto* foreign = new LazyMimeData([&] { foreignHook = true; });
    clip->setMimeData(foreign); foreign->armed = true;
    QSignalSpy readErrors(&policy, &hics::FilenamePastePolicy::readFailed);
    const auto unchanged = field.text();
    policy.paste(); settle();
    check(!foreignHook && !foreign->fired && readErrors.count() == 1 && field.text() == unchanged,
        "untrusted lazy provider cannot run retrieval on GUI thread");
    // Controlled pending own-text reads exercise stale-intent guards. These are
    // asynchronous lifecycle fixtures, not foreign platform delivery evidence.
    auto lazy = [&](std::function<void()> callback) {
        hics::FilenameClipboardReader::publishText("injected");
        policy.paste();
        check(policy.busy(), "owned publication read is asynchronous");
        callback();
        settle();
    };
    auto resetLazy = [&] {
        policy.setTarget(&field); policy.setBlocked(false); policy.setEscaped(false);
        field.setReadOnly(false); field.setText("stable"); field.select(1, 3);
    };
    resetLazy(); lazy([&] { field.setReadOnly(true); });
    check(field.text() == "stable" && !field.canUndo(), "pending readOnly transition prevents insertion/history");
    resetLazy(); lazy([&] { policy.setBlocked(true); });
    check(field.text() == "stable" && !field.canUndo(), "pending blocked transition prevents insertion/history");
    resetLazy(); lazy([&] { field.setText("new owner text"); });
    check(field.text() == "new owner text" && !field.canUndo(), "pending text change never overwritten");
    resetLazy(); lazy([&] { field.setText("other"); field.setText("stable"); field.select(1, 3); });
    check(field.text() == "stable" && field.selectionStart() == 1 && field.selectionEnd() == 3
        && !field.canUndo(), "text ABA invalidates stale clipboard return");
    resetLazy(); lazy([&] { policy.invalidateScope(); });
    check(field.text() == "stable" && field.selectionStart() == 1 && field.selectionEnd() == 3
        && !field.canUndo(), "scope reuse invalidates stale clipboard return");
    resetLazy(); lazy([&] { policy.setInputRevision(1); policy.setInputRevision(0); });
    check(field.text() == "stable" && !field.canUndo(), "input revision ABA invalidates stale clipboard return");
    resetLazy(); lazy([&] { field.setReadOnly(true); field.setReadOnly(false); field.select(1, 3); });
    check(field.text() == "stable" && !field.canUndo(), "readOnly ABA invalidates stale clipboard return");
    resetLazy(); lazy([&] { field.setCursorPosition(0); field.select(1, 3); });
    check(field.text() == "stable" && !field.canUndo(), "cursor/selection ABA invalidates stale clipboard return");
    resetLazy(); lazy([&] { policy.setEscaped(true); policy.setEscaped(false); });
    check(field.text() == "stable" && !field.canUndo(), "escape-mode ABA invalidates stale clipboard return");
    resetLazy(); lazy([&] { policy.setBlocked(true); policy.setBlocked(false); });
    check(field.text() == "stable" && !field.canUndo(), "pending ABA invalidates stale clipboard return");
    QQuickTextInput alternate(window.contentItem()); alternate.setText("alternate");
    resetLazy(); lazy([&] { policy.setTarget(&alternate); policy.setTarget(&field); });
    check(field.text() == "stable" && alternate.text() == "alternate" && !field.canUndo(),
        "target ABA invalidates stale clipboard return");
    QPointer<QQuickTextInput> doomed = new QQuickTextInput(window.contentItem());
    doomed->setText("doomed"); policy.setTarget(doomed);
    lazy([&] { delete doomed.data(); });
    check(!doomed && !policy.target(), "destroyed clipboard target is never dereferenced");
    resetLazy();
    QPointer<hics::FilenamePastePolicy> doomedPolicy = new hics::FilenamePastePolicy;
    doomedPolicy->setTarget(&field);
    hics::FilenameClipboardReader::publishText("injected");
    doomedPolicy->paste();
    check(doomedPolicy->busy(), "destruction fixture has pending read");
    delete doomedPolicy.data();
    QCoreApplication::processEvents();
    check(!doomedPolicy && field.text() == "stable" && !field.canUndo(),
        "destroyed policy is never dereferenced after pending read");
    resetLazy();
    hics::FilenameClipboardReader::publishText("old source");
    policy.paste();
    hics::FilenameClipboardReader::publishText("new source");
    settle();
    check(field.text() == "stable" && !field.canUndo(), "clipboard owner replacement cancels captured read");
    resetLazy();
    hics::FilenameClipboardReader::publishText("first");
    policy.paste();
    policy.paste();
    settle();
    check(field.text() == "sfirstble", "newest paste request wins over queued older callback");
    resetLazy();
    hics::FilenameClipboardReader::publishText("pending");
    policy.paste();
    QTest::keyClick(&window, Qt::Key_X);
    const auto typed = field.text();
    settle();
    check(field.text() == typed && field.text() != "spendingble", "typing cancels pending read and remains editable");
    for (const bool cut : {false, true}) {
        field.setReadOnly(false);field.setText("old.txt");field.selectAll();
        field.remove(0, field.text().size());field.undo();
        reportField("empty-range after undo", field);
        check(field.text() == "old.txt" && field.selectionStart() == field.selectionEnd(), "undo restores name with empty real range");
        hics::FilenameClipboardReader::publishText("clipboard sentinel");
        QTest::keyClick(&window, cut ? Qt::Key_X : Qt::Key_C, Qt::ControlModifier);
        check(clip->text() == "clipboard sentinel" && field.text() == "old.txt", "empty real range cannot copy/cut stale selectedText");
        field.deselect();field.selectAll();
        QTest::keyClick(&window, Qt::Key_C, Qt::ControlModifier);
        check(clip->text() == "old.txt", "explicit reselect copies complete restored name");
    }
    resetLazy();
    hics::FilenameClipboardReader::publishText("pending");
    policy.paste();
    policy.invalidateScope();
    check(!policy.busy() && policy.confirmationBlocked(), "cancel stops read but holds confirmation through current input delivery");
    QCoreApplication::sendPostedEvents(&policy, QEvent::MetaCall);
    check(!policy.busy() && !policy.confirmationBlocked(), "cancel clears admission on next event-loop turn");
    settle();
    check(field.text() == "stable" && !field.canUndo(), "cancelled read never inserts stale text");
    policy.paste();
    policy.invalidateScope();
    policy.paste();
    QCoreApplication::sendPostedEvents(&policy, QEvent::MetaCall);
    check(policy.busy(), "older deferred cancellation cannot clear newer read");
    settle();
    check(field.text() == "spendingble", "new read survives old deferred cancellation");
    resetLazy();
    hics::FilenameClipboardReader::publishText("pending");
    policy.paste();
    policy.setInputRevision(policy.inputRevision() + 1);
    policy.cut();
    check(field.text() == "sble" && clip->text() == "ta",
        "input cancellation holds confirmation without blocking Cut");
    settle();
    check(field.text() == "sble", "cancelled paste cannot overwrite Cut");
    for (const auto key : {Qt::Key_Return, Qt::Key_Enter, Qt::Key_Shift, Qt::Key_Control}) {
        resetLazy();
        hics::FilenameClipboardReader::publishText("pending");
        policy.paste();
        check(policy.busy(), "confirmation fixture starts with pending read");
        QKeyEvent press(QEvent::KeyPress, key, Qt::NoModifier);
        QCoreApplication::sendEvent(&field, &press);
        check(policy.busy() && field.text() == "stable", "confirmation/modifier does not cancel pending read");
        settle();
        check(field.text() == "spendingble", "pending paste survives confirmation/modifier");
    }
    resetLazy();
    QQuickTextInput nativeReadonly(window.contentItem());
    nativeReadonly.setText("stable");nativeReadonly.select(1, 3);
    reportField("native before readonly transition", nativeReadonly);
    reportField("policy before readonly transition", field);
    nativeReadonly.setReadOnly(true);field.setReadOnly(true);
    reportField("native after readonly transition", nativeReadonly);
    reportField("policy after readonly transition", field);
    check(field.text() == nativeReadonly.text() && field.cursorPosition() == nativeReadonly.cursorPosition()
        && field.selectionStart() == nativeReadonly.selectionStart() && field.selectionEnd() == nativeReadonly.selectionEnd()
        && field.selectedText() == nativeReadonly.selectedText(), "readonly transition matches untouched native Qt");
    // readOnly is a mode transition, not a guarantee that Qt preserves an old
    // selection. Select after the transition, as a user copies readonly text.
    nativeReadonly.deselect();nativeReadonly.select(1, 3);
    field.deselect();field.select(1, 3);
    reportField("native readonly Copy selection", nativeReadonly);
    reportField("policy readonly Copy selection", field);
    check(field.isReadOnly() && nativeReadonly.isReadOnly() && field.selectedText() == "ta"
        && nativeReadonly.selectedText() == "ta" && field.selectionStart() == 1 && field.selectionEnd() == 3
        && field.cursorPosition() == nativeReadonly.cursorPosition(), "readonly Copy actual selected range precondition");
    nativeReadonly.copy();
    const QString nativeReadonlyCopied = clip->text(); // untouched native baseline, eager own text only
    std::printf("OBSERVED native readonly copiedUtf8=%s\n", nativeReadonlyCopied.toUtf8().toHex().constData());
    check(nativeReadonlyCopied == "ta", "untouched native readonly Copy publishes selected bytes");
    policy.copy();
    const QString policyReadonlyCopied = clip->text(); // independent observation of this fixture's own publication
    std::printf("OBSERVED policy readonly copiedUtf8=%s\n", policyReadonlyCopied.toUtf8().toHex().constData());
    check(policyReadonlyCopied == nativeReadonlyCopied, "policy readonly Copy payload matches untouched native Qt");
    field.setReadOnly(false);field.setText("");policy.paste();settle();
    check(field.text() == "ta" && field.text() == nativeReadonlyCopied, "readonly Copy publishes through real owned clipboard");
    resetLazy();
    hics::FilenameClipboardReader::publishText("paste");policy.paste();
    policy.cut();
    check(field.text() == "stable", "Cut while pending cannot mutate editor");
    policy.invalidateScope();settle();
    QQuickTextInput nativeCut(window.contentItem());
    nativeCut.setText("old.txt");nativeCut.select(3, 0);nativeCut.cut();
    field.setText("old.txt");field.select(3, 0);policy.cut();
    check(field.text() == nativeCut.text() && field.cursorPosition() == nativeCut.cursorPosition(),
        "policy Cut matches native selected deletion");
    nativeCut.undo();field.undo();
    check(field.text() == nativeCut.text() && field.cursorPosition() == nativeCut.cursorPosition()
        && field.selectionStart() == nativeCut.selectionStart() && field.selectionEnd() == nativeCut.selectionEnd()
        && field.selectedText() == nativeCut.selectedText() && field.canUndo() == nativeCut.canUndo()
        && field.canRedo() == nativeCut.canRedo(), "policy Cut Undo matches untouched native Qt");
    nativeCut.redo();field.redo();
    check(field.text() == nativeCut.text(), "policy Cut Redo matches untouched native Qt");
    field.setText("\\xFF");field.selectAll();policy.copy();
    field.setText("");policy.setEscaped(true);policy.paste();settle();
    check(field.text() == "\\xFF", "owned Copy and paste preserve printable byte escape exactly");
    resetLazy();
    if (clip->supportsSelection()) {
        field.setText(""); hics::FilenameClipboardReader::publishText("primary\nname", true);
        policy.paste(true); settle(); check(field.text() == "primary name", "PRIMARY explicit policy route");
        field.setText("old"); field.setCursorPosition(3);
        QMouseEvent release(QEvent::MouseButtonRelease, QPointF(10, 10), QPointF(10, 10), Qt::MiddleButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(&field, &release); settle();
        check(field.text() == "oldprimary name", "middle release uses PRIMARY policy");
        field.setText("stable"); field.selectAll();
        hics::FilenameClipboardReader::publishText("primary", true);
        bool invalidateOnDeselect = true;
        const auto connection = QObject::connect(&field, &QQuickTextInput::selectedTextChanged, &policy, [&] {
            if (invalidateOnDeselect) { invalidateOnDeselect = false; policy.invalidateScope(); }
        });
        policy.paste(true); settle();
        QObject::disconnect(connection);
        check(field.text() == "stable" && !field.canUndo(), "PRIMARY deselection callback revalidates scope before insert");
    } else std::puts("SKIP PRIMARY unsupported by fixture platform; test Wayland app with Wayland and XWayland peers");
    std::puts("PASS filename-paste-policy");
}
