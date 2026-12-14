#pragma once
#include <QJsonObject>
#include <QSslSocket>
#include <functional>

namespace LLSharing {
// The streaming process stays on SDL's event loop. Only the separate
// transfer process and the annotation host need Qt widgets and clipboard.
int runClient();
void accept(QSslSocket* socket, bool clipboard);
void closeClipboard();
bool clipboardRunning();
void closeFiles();
void launch(const QJsonObject& config);
void closeClient();
void tick();
bool running();
QString lastError();
}
