#pragma once

// Keep the actual activation separate so the progress clock starts on
// activation, not on opening the overflow menu or navigating its entries.
static bool prepareJournalCommand(QQuickWindow *window, auto activate) {
    auto *command = window->findChild<QQuickItem *>("recoveryButton");
    if (!command || !command->isEnabled()) qFatal("Missing enabled journal command");
    if (command->isVisible()) return false;
    auto *more = window->findChild<QQuickItem *>("toolbarMore");
    if (!more || !more->isVisible() || !more->isEnabled()) qFatal("Missing toolbar overflow");
    activate(more);
    auto *menu = window->findChild<QObject *>("toolbarMoreMenu");
    if (!menu || !QTest::qWaitFor([&] { return menu->property("opened").toBool(); }))
        qFatal("Toolbar overflow did not open");
    for (int i = 0; i <= menu->property("count").toInt(); ++i) {
        auto *list = menu->property("contentItem").value<QQuickItem *>();
        auto *row = list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
        if (row && row->isEnabled() && row->property("text") == command->property("text"))
            return true;
        QTest::keyClick(window, Qt::Key_Down);
    }
    qFatal("Journal unreachable in overflow");
}
