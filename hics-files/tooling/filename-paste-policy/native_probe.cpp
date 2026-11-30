// Standalone native baseline: intentionally never compiles or links policy code.
#include <QtQuick/private/qquicktextinput_p.h>
#include <QGuiApplication>
#include <QClipboard>
#include <cstdio>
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
}
