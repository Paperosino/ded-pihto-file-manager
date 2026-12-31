#pragma once
#include <QString>

class QQmlApplicationEngine;
int runManual(QQmlApplicationEngine &engine, const QString &source, const QString &destination, const QString &frames, bool film);
