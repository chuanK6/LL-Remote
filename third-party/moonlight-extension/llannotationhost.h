#pragma once
#include <QJsonObject>
#include <QString>
class QScreen;

namespace LLAnnotation {
// Standalone Qt helper within the bundled Moonlight binary, supervised by LL.
int runHost();
QScreen* hostScreen(const QString& output);
}
