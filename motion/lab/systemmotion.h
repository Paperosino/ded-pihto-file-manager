#pragma once
class QObject;

// The application owns the platform connection. No GLib dependency in MotionQuick.
void followSystemMotion(QObject *window);
