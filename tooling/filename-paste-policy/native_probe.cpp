// Standalone native baseline: intentionally never compiles or links policy code.
#include <QtQuick/private/qquicktextinput_p.h>
#include <QGuiApplication>
#include <QClipboard>
#include <cstdio>
static void report(const char* stage, const QQuickTextInput& field) {
    std::printf("OBSERVED native %s: textUtf8=%s cursor=%d range=%d..%d selectedUtf8=%s undo=%d redo=%d\n",
        stage, field.text().toUtf8().toHex().constData(), field.cursorPosition(),
        field.selectionStart(), field.selectionEnd(), field.selectedText().toUtf8().toHex().constData(),
        field.canUndo(), field.canRedo());
}
int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    std::printf("SDK=%s runtime=%s platform=%s\n", QT_VERSION_STR, qVersion(), qPrintable(QGuiApplication::platformName()));
    QQuickTextInput field;
    auto* clip = QGuiApplication::clipboard();
    const QString breaks = QStringLiteral("a\r\nb\nc\rd\u2028e\u2029f");
    clip->setText(breaks); field.paste();
    if (field.text() != breaks) { std::fputs("FAIL native newline storage differs from source expectation\n", stderr); return 1; }
    std::puts("PASS native text storage preserves line breaks");
    field.setText(""); clip->setText(QString(260, u'a')); field.paste();
    if (field.text().size() != 260) { std::fputs("FAIL native byte-budget negative oracle\n", stderr); return 1; }
    std::puts("PASS native paste accepts >255 ASCII bytes; filename policy is required");
    // Independent untouched Qt backward-selection history baseline. Report all
    // getters; do not invent a selection/active-edge guarantee Qt does not make.
    QQuickTextInput backward;
    backward.setText("old.txt"); backward.select(3, 0); clip->setText("new");
    report("backward selection before paste", backward);
    if (backward.cursorPosition() != 0 || backward.selectionStart() != 0 || backward.selectionEnd() != 3) {
        std::fputs("FAIL native backward selection precondition\n", stderr); return 1;
    }
    backward.paste(); report("backward paste", backward);
    if (backward.text() != "new.txt") { std::fputs("FAIL native backward paste text\n", stderr); return 1; }
    backward.undo(); report("backward paste undo", backward);
    if (backward.text() != "old.txt") { std::fputs("FAIL native backward undo text\n", stderr); return 1; }
    backward.redo(); report("backward paste redo", backward);
    if (backward.text() != "new.txt") { std::fputs("FAIL native backward redo text\n", stderr); return 1; }
    std::puts("PASS untouched native backward paste text/undo/redo; selection getters reported separately");
}
