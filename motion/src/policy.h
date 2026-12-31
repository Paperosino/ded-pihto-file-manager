#pragma once
#include <QObject>
#include <QtQml/qqmlregistration.h>

namespace MotionPolicy {
Q_NAMESPACE
QML_ELEMENT
enum Mode { Full = 0, Reduced = 1, Off = 2 };
Q_ENUM_NS(Mode)
enum Purpose { Transition, Gesture, WaitingForData, LongOperation };
Q_ENUM_NS(Purpose)
}
