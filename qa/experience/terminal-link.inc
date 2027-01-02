// E08. A real Zsh PTY and real split views, only test-owned files under /work.
auto click = [&](const char *id) {
    auto *button = panel()->findChild<QQuickItem *>(id);
    check(button && button->isVisible() && button->isEnabled(), id);
    QTest::mouseClick(window, Qt::LeftButton, Qt::NoModifier,
                      button->mapToScene(button->boundingRect().center()).toPoint());
};
auto command = [&](const QByteArray &line) {
    auto *terminal = panel()->findChild<QQuickItem *>("linkedTerminal");
    check(terminal && terminal->isVisible(), "linked terminal");
    terminal->forceActiveFocus();
    for (char c : line)
        QTest::keyClick(window, c);
    key(Qt::Key_Return);
};
click("terminalLink");
wait([&] { return panel()->property("connected").toBool(); }, "Zsh connected");
// Do not race a real user command against the asynchronous directory
// change. Observe the actual child cwd in the private PID namespace.
QString proc;
for (const auto &pid : QDir("/proc").entryList(QDir::Dirs)) {
    const auto candidate = "/proc/" + pid;
    if (pid.toInt() > 1 && QFile::symLinkTarget(candidate + "/exe") == "/usr/bin/zsh") {
        check(proc.isEmpty(), "unique Zsh");
        proc = candidate;
    }
}
check(!proc.isEmpty(), "Zsh process");
auto cwd = [&](const QByteArray &path) {
    wait([&] { return QFile::symLinkTarget(proc + "/cwd").toUtf8() == path; },
         "Zsh cwd acknowledged");
};
cwd(target);
command("pwd > /work/first");
wait([&] { return receipt("first") == target + '\n'; }, "initial path with spaces");
command("cd ..");
wait([&] { return location() == "/work/home" && !model->property("busy").toBool(); },
     "shell to panel");
click("terminalLink");
check(panel()->property("paused").toBool(), "paused");
command("cd -; pwd > /work/paused");
wait([&] { return receipt("paused") == target + '\n'; }, "paused shell change");
wait([&] {
    auto *path = panel()->findChild<QQuickItem *>("terminalPromptPath");
    return path && path->isVisible() && panel()->property("promptPath").toString().toUtf8() == target;
}, "paused shell reports its own directory");
check(location() == "/work/home", "paused panel");
click("terminalLink");
cwd("/work/home");
command("pwd > /work/resumed");
wait([&] { return receipt("resumed") == "/work/home\n"; }, "resume follows panel");
command("touch /work/reading; read -r answer; echo $answer > /work/answer");
wait([&] { return QFile::exists("/work/reading"); }, "reading stdin");
view->forceActiveFocus();
key(Qt::Key_Home);
key(Qt::Key_Return);
wait(atTarget, "enter child during read");
check(!QFile::exists("/work/answer"), "no command injection");
command("sentinel");
wait([&] { return receipt("answer") == "sentinel\n"; }, "unchanged stdin");
cwd(target);
command("pwd > /work/after");
wait([&] { return receipt("after") == target + '\n'; }, "deferred directory");
view->forceActiveFocus();
const qreal singleWidth = view->width();
key(Qt::Key_E, toggle);
wait([&] { return window->property("secondaryActive").toBool() &&
                   panel()->property("folderPath").toString().toUtf8() == target; }, "split");
wait([&] { return view->width() > 0 && view->width() < singleWidth; }, "split geometry");
auto *flight = view->property("folderFlight").value<QObject *>();
check(flight && flight->property("running").isValid(), "folder transition available");
check(!flight->property("running").toBool() ||
          flight->property("targetRect").toRectF().width() <= view->width() + 1,
      "old folder transition must not cover the second pane");
key(Qt::Key_Up, Qt::AltModifier);
wait([&] { return panel()->property("folderPath").toString() == "/work/home"; }, "other pane");
cwd("/work/home");
command("pwd > /work/secondary");
wait([&] { return receipt("secondary") == "/work/home\n"; }, "secondary cwd");
view->forceActiveFocus();
wait([&] { return !window->property("secondaryActive").toBool() &&
                   panel()->property("folderPath").toString().toUtf8() == target; }, "first pane");
cwd(target);
command("pwd > /work/primary");
wait([&] { return receipt("primary") == target + '\n'; }, "primary cwd");
// Pause must also withdraw a queued directory change while stdin is busy.
command("touch /work/second; read -r answer; echo $answer > /work/secondanswer");
wait([&] { return QFile::exists("/work/second"); }, "second reader");
view->forceActiveFocus();
key(Qt::Key_Up, Qt::AltModifier);
wait([&] { return panel()->property("folderPath").toString() == "/work/home"; }, "pending path");
click("terminalLink");
command("unchanged");
wait([&] { return receipt("secondanswer") == "unchanged\n"; }, "pause keeps input");
command("pwd > /work/held");
wait([&] { return receipt("held") == target + '\n'; }, "pause withdraws pending change");
click("terminalLink");
cwd("/work/home");
command("pwd > /work/latest");
wait([&] { return receipt("latest") == "/work/home\n"; }, "resume latest folder");
check(!panel()->property("failed").toBool(), "no link errors");
check(window->grabWindow().save("/work/linked.png"), "linked capture");
click("terminalOriginal");
check(!panel()->property("linked").toBool(), "original shell restored");
fprintf(stderr, "PASS terminal link\n");
qApp->quit();
return;
