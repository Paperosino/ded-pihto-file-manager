#include "filename_paste_policy.h"
#include <QGuiApplication>
#include <QClipboard>
#include <QInputMethodEvent>
#include <QQuickWindow>
#include <QTest>
#include <cstdio>
#include <cstdlib>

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
    auto paste = [&](QString initial, int start, int end, QString payload, QString expected, bool escaped = false) {
        field.setText(initial); field.select(start, end);
        policy.setProperty("escaped", escaped); clip->setText(payload); policy.paste();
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
    field.setText("\\xFF.txt"); field.select(1, 2); clip->setText("a"); policy.paste();
    check(field.text() == "\\xFF.txt" && field.selectionStart() == 1 && field.selectionEnd() == 2,
        "invalid partial escape selection remains intact");
    policy.setProperty("escaped", false);
    field.setText("old"); field.selectAll(); clip->setText("new\nname");
    QTest::keyClick(&window, Qt::Key_V, Qt::ControlModifier);
    check(field.text() == "new name", "Ctrl+V routes through policy");
    field.undo(); check(field.text() == "old", "Ctrl+V native undo");
    field.selectAll(); QTest::keyClick(&window, Qt::Key_Insert, Qt::ShiftModifier);
    check(field.text() == "new name", "Shift+Insert routes through policy");
    field.setText("o"); field.setCursorPosition(1);
    QTest::keyClick(&window, Qt::Key_A);
    clip->setText("b"); policy.paste();
    QTest::keyClick(&window, Qt::Key_C);
    check(field.text() == "oabc", "typing-paste-typing precondition");
    field.undo(); check(field.text() == "oab", "typing after paste is separate undo");
    field.undo(); check(field.text() == "oa", "paste is separate undo");
    field.undo(); check(field.text() == "o", "typing before paste retained in history");
    field.redo(); field.redo(); field.redo(); check(field.text() == "oabc", "native redo chain");
    field.setText("new name");
    field.setReadOnly(true); clip->setText("blocked"); policy.paste();
    check(field.text() == "new name", "read-only paste no-op"); field.setReadOnly(false);
    policy.setProperty("blocked", true); policy.paste(); check(field.text() == "new name", "pending paste no-op");
    policy.setProperty("blocked", false);
    QInputMethodEvent composing("preedit", {}); QCoreApplication::sendEvent(&field, &composing);
    check(field.isInputMethodComposing(), "IME precondition"); policy.paste();
    check(field.text() == "new name" && field.isInputMethodComposing(), "IME paste preserves composition");
    QInputMethodEvent cancel; QCoreApplication::sendEvent(&field, &cancel);
    field.setText(QString(255, u'a')); field.setCursorPosition(255);
    QTest::keyClick(&window, Qt::Key_B);
    check(field.text() == QString(255, u'a') + "b", "ordinary typing is not silently truncated");
    if (clip->supportsSelection()) {
        field.setText(""); clip->setText("primary\nname", QClipboard::Selection);
        policy.paste(true); check(field.text() == "primary name", "PRIMARY explicit policy route");
        field.setText("old"); field.setCursorPosition(3);
        QMouseEvent release(QEvent::MouseButtonRelease, QPointF(10, 10), QPointF(10, 10), Qt::MiddleButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(&field, &release);
        check(field.text() == "oldprimary name", "middle release uses PRIMARY policy");
    } else std::puts("SKIP PRIMARY unsupported by platform; test on Wayland/X11 as well");
    std::puts("PASS filename-paste-policy");
}
