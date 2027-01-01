#pragma once
#include <QJsonObject>
#include <atomic>
#include <functional>
struct _VIDEO_STATS;
struct SDL_Window;
namespace Overlay { class OverlayManager; }

// LL session management; the upstream stream protocol and decoder stay intact.
class LLRemoteBridge {
public:
    static constexpr int EventCode = 0x4c4c;
    static constexpr int PerformanceEvent = 0x4c51;
    // The LL parent owns retries only for a display recovery launch.
    // Preserve Qt's normal session teardown, without an intermediate modal.
    inline static std::atomic<int> launchFailure{0};
    static bool reportLaunchFailure(int status) {
        if (qgetenv("LLREMOTE_DISPLAY_RECOVERY") != "1" || (status != 503 && status != 408)) return false;
        launchFailure.store(status == 503 ? 75 : 76);
        return true;
    }
    static void refreshPerformance(SDL_Window* window, Overlay::OverlayManager& overlay);
    static int listAudioOutputs();
    static void start();
    static void setConnected(bool connected);
    static void setSettingsVisible(bool visible);
    static void processRequest(const std::function<bool(const QJsonObject&)>& apply);
    static void publishMetrics(const _VIDEO_STATS& stats, double bitrateMbps);
    static bool applyAudio(int volume, bool muted);
};
