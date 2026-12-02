#pragma once
#include <QJsonObject>
#include <functional>
struct _VIDEO_STATS;

// LL session management; the upstream stream protocol and decoder stay intact.
class LLRemoteBridge {
public:
    static constexpr int EventCode = 0x4c4c;
    static void start();
    static void setConnected(bool connected);
    static void setSettingsVisible(bool visible);
    static void processRequest(const std::function<bool(const QJsonObject&)>& apply);
    static void publishMetrics(const _VIDEO_STATS& stats, double bitrateMbps);
    static bool applyAudio(int volume, bool muted);
};
