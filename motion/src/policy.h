#pragma once
#include <QtQml/qqmlregistration.h>

namespace MotionPolicy {
Q_NAMESPACE
QML_ELEMENT
enum Mode { Full = 0, Reduced = 1, Off = 2 };
Q_ENUM_NS(Mode)
}
