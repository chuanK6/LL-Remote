#pragma once
#include <QString>
#include <memory>

namespace LLAnnotation {
class PrivacyScreen {
public:
    PrivacyScreen();
    ~PrivacyScreen();
    QString apply(const QString& mode, int wallpaper);
    QString check();
    bool stop();
private:
    struct State;
    std::unique_ptr<State> state;
};
}
