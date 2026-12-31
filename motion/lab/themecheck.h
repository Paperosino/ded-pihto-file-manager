#pragma once
#include <QGuiApplication>
#include <QKeyEvent>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <cmath>

inline int checkThemes(QQuickWindow *window) {
    if (!window)
        return 2;
    QPointer<QObject> model = window->findChild<QObject *>("scene");
    QPointer<QQuickItem> input = window->findChild<QQuickItem *>("editor");
    auto *track = window->findChild<QQuickItem *>("track");
    auto *heading = window->findChild<QQuickItem *>("heading");
    auto *indicator = window->findChild<QQuickItem *>("modeIndicator");
    if (!model || !input || !track || !heading || !indicator)
        return 3;
    window->requestActivate();
    QCoreApplication::processEvents();
    input->forceActiveFocus();
    auto key = [&](int code, Qt::KeyboardModifiers mods, QString text = {}) {
        for (auto action : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent event(action, code, mods, text);
            QCoreApplication::sendEvent(window, &event);
        }
        QCoreApplication::processEvents();
    };
    key(Qt::Key_A, Qt::NoModifier, "a");
    key(Qt::Key_B, Qt::NoModifier, "b");
    key(Qt::Key_C, Qt::NoModifier, "c");
    key(Qt::Key_Left, Qt::ShiftModifier);
    window->setProperty("expanded", true);
    for (int i = 0; i < 3; ++i) {
        if (i)
            key(Qt::Key_T, Qt::ControlModifier | Qt::ShiftModifier);
        const bool dark = i != 1;
        if (!model || !input || model != window->findChild<QObject *>("scene")
            || window->activeFocusItem() != input || input->property("text").toString() != "abc"
            || model->property("name").toString() != "abc" || !model->property("expanded").toBool()
            || input->property("cursorPosition").toInt() != 2 || input->property("selectedText").toString() != "c")
            return 4;
        if (window->property("expressive").toBool() != dark
            || track->height() != (dark ? 120 : 112) || track->property("radius").toDouble() != (dark ? 24 : 5)
            || track->property("color").value<QColor>() != QColor(dark ? "#392d35" : "#e2e7ee")
            || heading->property("font").value<QFont>().pixelSize() != (dark ? 24 : 21))
            return 5;
        auto y = [](QColor c) {
            const auto linear = [](double v) { return v <= 0.04045 ? v/12.92 : std::pow((v+0.055)/1.055, 2.4); };
            return 0.2126*linear(c.redF()) + 0.7152*linear(c.greenF()) + 0.0722*linear(c.blueF());
        };
        const double fg = y(heading->property("color").value<QColor>()), bg = y(window->color());
        const double ratio = (std::max(fg,bg)+0.05)/(std::min(fg,bg)+0.05);
        const auto arrow = y(indicator->property("color").value<QColor>());
        const auto surface = y(track->property("color").value<QColor>());
        const auto arrowRatio = (std::max(arrow,surface)+0.05)/(std::min(arrow,surface)+0.05);
        if (!indicator->isVisible() || indicator->width() <= 0 || arrowRatio < 3 || ratio < 4.5)
            return 6;
        qInfo() << "theme" << dark << "contrast" << ratio << "indicator" << arrowRatio << "selection and model retained";
        if (qEnvironmentVariableIsSet("MOTION_CAPTURE_DIR")) {
            auto *mode = window->findChild<QObject *>("mode");
            if (!mode)
                return 7;
            mode->setProperty("currentIndex", 2);
            QCoreApplication::processEvents();
            const auto file = qEnvironmentVariable("MOTION_CAPTURE_DIR") + "/" + QString::number(i) + ".png";
            if (!window->grabWindow().save(file))
                return 8;
        }
    }
    key(Qt::Key_D, Qt::NoModifier, "d");
    return model && model->property("name").toString() == "abd" ? 0 : 9;
}
