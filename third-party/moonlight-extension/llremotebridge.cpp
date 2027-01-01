#include "llremotebridge.h"
#include "llremoteinputgate.h"
#include "llannotation.h"
#include "../streaming/video/decoder.h"
#include "../streaming/video/overlaymanager.h"
#include <QPainter>
#include <QImage>
#include <QCoreApplication>
#include <QDateTime>
#include <QEventLoop>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLocalServer>
#include <QLocalSocket>
#include <QThread>
#include <QTimer>
#include <atomic>
#include <cstdio>
#include <deque>
#include <memory>
#include <mutex>
#ifdef Q_OS_WIN32
#define NOMINMAX
#include <windows.h>
#include <mmdeviceapi.h>
#include <audiopolicy.h>
#include <wrl/client.h>
#endif

namespace {
std::atomic<bool> connected{false};
std::atomic<bool> transportConnected{false};
std::atomic<bool> enabled{false};
std::atomic<bool> settingsVisible{false};
std::mutex metricsLock;
QJsonObject metrics;
std::atomic<bool> performanceEnabled{false};

void schedulePerformance() {
    SDL_Event event{};
    event.type = SDL_USEREVENT;
    event.user.code = LLRemoteBridge::PerformanceEvent;
    SDL_PushEvent(&event);
}

enum class RequestState { Pending, Running, Succeeded, Failed };
struct Request {
    QJsonObject data;
    std::atomic<RequestState> state{RequestState::Pending};
};
std::mutex requestLock;
std::deque<std::shared_ptr<Request>> requests;

void respond(QLocalSocket* socket, bool ok) {
    QJsonObject response{{"version", 1}, {"ok", ok}};
    if (ok) {
        response["connected"] = connected.load();
        response["settingsVisible"] = settingsVisible.load();
        response["viewingSupported"] = true;
        response["viewing"] = LLRemoteInput::watching.load();
        response["annotation"] = LLAnnotation::status();
        response["privacyScreen"] = LLAnnotation::privacyStatus();
        response["sharing"] = LLAnnotation::sharingStatus();
        std::lock_guard<std::mutex> guard(metricsLock);
        response["metrics"] = metrics;
    }
    socket->write(QJsonDocument(response).toJson(QJsonDocument::Compact) + '\n');
    socket->disconnectFromServer();
}

bool tokenMatches(const QByteArray& expected, const QByteArray& actual) {
    if (expected.size() != actual.size()) return false;
    unsigned char diff = 0;
    for (int i = 0; i < expected.size(); ++i) diff |= expected.at(i) ^ actual.at(i);
    return diff == 0;
}
}

// Run before Qt window creation or loading any hosts. SDL opens playback
// devices by their UTF-8 names, not by Windows endpoint IDs.
int LLRemoteBridge::listAudioOutputs() {
    if (SDL_InitSubSystem(SDL_INIT_AUDIO) != 0) return 1;
    QJsonArray devices;
    const int count = SDL_GetNumAudioDevices(0);
    for (int i = 0; i < count; ++i) {
        if (const auto name = SDL_GetAudioDeviceName(i, 0))
            devices.append(QString::fromUtf8(name));
    }
    SDL_QuitSubSystem(SDL_INIT_AUDIO);
    if (count < 0) return 1;
    const auto output = QJsonDocument(devices).toJson(QJsonDocument::Compact);
    return std::fwrite(output.constData(), 1, output.size(), stdout) == size_t(output.size())
        && std::fflush(stdout) == 0 ? 0 : 1;
}

void LLRemoteBridge::start() {
    if (qgetenv("LLREMOTE_ANNOTATION_HOST") == "1") return;
    const QByteArray pipe = qgetenv("LLREMOTE_PIPE_NAME");
    const QByteArray token = qgetenv("LLREMOTE_SESSION_TOKEN");
    if (!pipe.startsWith("LLRemote-") || token.size() != 64) return;
    for (char c : pipe) if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-')) return;
    enabled.store(true);
    LLRemoteInput::watching.store(qgetenv("LLREMOTE_VIEWING") == "1");
    auto thread = QThread::create([pipe, token] {
        QLocalServer server;
        server.setSocketOptions(QLocalServer::UserAccessOption);
        QObject::connect(&server, &QLocalServer::newConnection, &server, [&server, token] {
            while (auto socket = server.nextPendingConnection()) {
                QObject::connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
                QObject::connect(socket, &QLocalSocket::readyRead, socket, [socket, token] {
                    if (socket->property("ll-request-received").toBool()) return;
                    auto buffer = socket->property("ll-buffer").toByteArray();
                    buffer += socket->read(65537 - buffer.size());
                    if (buffer.size() > 65536) { socket->disconnectFromServer(); return; }
                    const int newline = buffer.indexOf('\n');
                    if (newline < 0) { socket->setProperty("ll-buffer", buffer); return; }
                    socket->setProperty("ll-request-received", true);
                    const auto request = QJsonDocument::fromJson(buffer.left(newline)).object();
                    const auto action = request["action"].toString();
                    const bool authorized = request["version"].toInt() == 1 &&
                        tokenMatches(token, request["token"].toString().toUtf8());
                    if (authorized && action == "status") {
                        const auto payload = request.value("payload").toObject();
                        const auto clipboard = payload.value("clipboard");
                        if (clipboard.isBool()) LLAnnotation::setClipboardEnabled(clipboard.toBool());
                        const auto performance = payload.value("performance");
                        if (performance.isBool() && performanceEnabled.exchange(performance.toBool()) != performance.toBool()) {
                            schedulePerformance();
                        }
                    }
                    if (!authorized || action == "status") {
                        respond(socket, authorized);
                        return;
                    }
                    if (action != "apply" && action != "disconnect" && action != "input") {
                        respond(socket, false);
                        return;
                    }
                    const auto command = std::make_shared<Request>();
                    command->data = request;
                    {
                        std::lock_guard<std::mutex> guard(requestLock);
                        if (!connected.load() || requests.size() >= 16) {
                            respond(socket, false);
                            return;
                        }
                        SDL_Event event{};
                        event.type = SDL_USEREVENT;
                        event.user.code = EventCode;
                        if (SDL_PushEvent(&event) != 1) {
                            respond(socket, false);
                            return;
                        }
                        requests.push_back(command);
                    }
                    QObject::connect(socket, &QLocalSocket::disconnected, socket, [command] {
                        auto pending = RequestState::Pending;
                        command->state.compare_exchange_strong(pending, RequestState::Failed);
                    });
                    auto timer = new QTimer(socket);
                    QObject::connect(timer, &QTimer::timeout, socket, [socket, timer, command] {
                        const auto state = command->state.load();
                        if (state == RequestState::Pending || state == RequestState::Running) return;
                        timer->stop();
                        respond(socket, state == RequestState::Succeeded);
                    });
                    timer->start(10);
                });
            }
        });
        if (!server.listen(QString::fromUtf8(pipe))) return;
        QEventLoop loop;
        loop.exec();
    });
    QObject::connect(QCoreApplication::instance(), &QCoreApplication::aboutToQuit, QCoreApplication::instance(), [thread] { thread->quit(); thread->wait(3000); });
    thread->start();
}

void LLRemoteBridge::setConnected(bool value) {
    transportConnected.store(value);
    if (!value) {
        performanceEnabled.store(false);
        std::lock_guard<std::mutex> guard(requestLock);
        connected.store(false);
        for (const auto& request : requests) request->state.store(RequestState::Failed);
        requests.clear();
    }
}

void LLRemoteBridge::processRequest(const std::function<bool(const QJsonObject&)>& apply) {
    std::shared_ptr<Request> request;
    {
        std::lock_guard<std::mutex> guard(requestLock);
        if (requests.empty()) return;
        request = std::move(requests.front());
        requests.pop_front();
    }
    auto pending = RequestState::Pending;
    if (request->state.compare_exchange_strong(pending, RequestState::Running)) {
        request->state.store(apply(request->data) ? RequestState::Succeeded : RequestState::Failed);
    }
}
void LLRemoteBridge::setSettingsVisible(bool visible) { settingsVisible.store(visible); }

void LLRemoteBridge::publishMetrics(const _VIDEO_STATS& stats, double bitrateMbps) {
    if (!enabled.load() || !transportConnected.load()) return;
    if (!connected.load() && stats.renderedFrames > 0) {
        connected.store(true);
        fprintf(stdout, "LLREMOTE_STREAM_READY\n");
        fflush(stdout);
        bool ok = false;
        const int volume = qgetenv("LLREMOTE_AUDIO_VOLUME").toInt(&ok);
        applyAudio(ok ? qBound(0, volume, 100) : 75, qgetenv("LLREMOTE_AUDIO_MUTED") == "1");
    }
    QJsonObject data;
    data["fps"] = stats.renderedFps;
    data["bitrateMbps"] = bitrateMbps;
    uint32_t rtt = 0, variance = 0;
    data["networkMs"] = LiGetEstimatedRttInfo(&rtt, &variance) ? QJsonValue(double(rtt)) : QJsonValue(QJsonValue::Null);
    data["decodeMs"] = stats.decodedFrames ? QJsonValue(double(stats.totalDecodeTimeUs) / stats.decodedFrames / 1000) : QJsonValue(QJsonValue::Null);
    data["renderMs"] = stats.renderedFrames ? QJsonValue(double(stats.totalRenderTimeUs) / stats.renderedFrames / 1000) : QJsonValue(QJsonValue::Null);
    data["droppedPercent"] = stats.totalFrames ? QJsonValue(double(stats.networkDroppedFrames + stats.pacerDroppedFrames) / stats.totalFrames * 100) : QJsonValue(QJsonValue::Null);
    data["updatedAt"] = QDateTime::currentDateTimeUtc().toString(Qt::ISODate);
    {
        std::lock_guard<std::mutex> guard(metricsLock);
        metrics = data;
    }
    if (performanceEnabled.load()) schedulePerformance();
}

// Only the SDL event thread touches the window and the renderer. The transparent
// right and bottom margins are part of the texture, keeping each backend aligned.
void LLRemoteBridge::refreshPerformance(SDL_Window* window, Overlay::OverlayManager& overlay) {
    if (!performanceEnabled.load()) {
        overlay.setOverlayPixels(Overlay::OverlayPerformance, nullptr);
        return;
    }
    if (!window) return;
    int width = 0, height = 0;
    SDL_GetWindowSizeInPixels(window, &width, &height);
    if (width <= 0 || height <= 0) return;
    float dpi = 96;
    if (SDL_GetDisplayDPI(SDL_GetWindowDisplayIndex(window), nullptr, &dpi, nullptr) != 0) dpi = 96;
    const double scale = qMin(qBound(1.0, dpi / 96.0, 4.0), qMin(width / 208.0, height / 161.0));
    auto surface = SDL_CreateRGBSurfaceWithFormat(0, qMax(1, qRound(208 * scale)),
        qMax(1, qRound(161 * scale)), 32, SDL_PIXELFORMAT_ARGB8888);
    if (!surface) return;
    QJsonObject snapshot;
    {
        std::lock_guard<std::mutex> guard(metricsLock);
        snapshot = metrics;
    }
    QImage image(static_cast<uchar*>(surface->pixels), surface->w, surface->h, surface->pitch, QImage::Format_ARGB32);
    image.fill(Qt::transparent);
    QPainter painter(&image);
    painter.scale(scale, scale);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(QColor(255, 255, 255, 40));
    painter.setBrush(QColor(32, 36, 42, 160));
    painter.drawRoundedRect(QRectF(0.5, 0.5, 191, 144), 8, 8);
    QFont font(QStringLiteral("Microsoft YaHei UI"));
    font.setPixelSize(13);
    font.setWeight(QFont::DemiBold);
    painter.setFont(font);
    painter.setPen(Qt::white);
    painter.drawText(QRect(12, 6, 168, 20), Qt::AlignVCenter, QStringLiteral("远控性能"));
    font.setPixelSize(11);
    font.setWeight(QFont::Normal);
    painter.setFont(font);
    static const struct { const char* key; QString label, unit; } rows[] = {
        {"fps", QStringLiteral("帧率"), QStringLiteral(" FPS")},
        {"bitrateMbps", QStringLiteral("实际码率"), QStringLiteral(" Mbps")},
        {"networkMs", QStringLiteral("网络延迟"), QStringLiteral(" ms")},
        {"decodeMs", QStringLiteral("解码延迟"), QStringLiteral(" ms")},
        {"renderMs", QStringLiteral("渲染延迟"), QStringLiteral(" ms")},
        {"droppedPercent", QStringLiteral("丢帧"), QStringLiteral("%")},
    };
    int y = 29;
    for (const auto& row : rows) {
        const auto value = snapshot.value(QLatin1String(row.key));
        const auto text = value.isDouble() ? QString::number(value.toDouble(), 'f', 1) + row.unit : QStringLiteral("—");
        const QRect line(12, y, 168, 18);
        painter.setPen(QColor(255, 255, 255, 190));
        painter.drawText(line, Qt::AlignLeft | Qt::AlignVCenter, row.label);
        painter.setPen(Qt::white);
        painter.drawText(line, Qt::AlignRight | Qt::AlignVCenter, text);
        y += 18;
    }
    painter.end();
    overlay.setOverlayPixels(Overlay::OverlayPerformance, surface);
}

bool LLRemoteBridge::applyAudio(int volume, bool muted) {
#ifdef Q_OS_WIN32
    using Microsoft::WRL::ComPtr;
    const HRESULT init = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    ComPtr<IMMDeviceEnumerator> enumerator;
    bool applied = false;
    if (SUCCEEDED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&enumerator)))) {
        ComPtr<IMMDeviceCollection> devices;
        if (SUCCEEDED(enumerator->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &devices))) {
            UINT count = 0;
            devices->GetCount(&count);
            for (UINT i = 0; i < count; ++i) {
                ComPtr<IMMDevice> device;
                ComPtr<IAudioSessionManager2> manager;
                ComPtr<IAudioSessionEnumerator> sessions;
                if (FAILED(devices->Item(i, &device)) || FAILED(device->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, &manager)) || FAILED(manager->GetSessionEnumerator(&sessions))) continue;
                int count = 0;
                sessions->GetCount(&count);
                for (int n = 0; n < count; ++n) {
                    ComPtr<IAudioSessionControl> control;
                    ComPtr<IAudioSessionControl2> control2;
                    ComPtr<ISimpleAudioVolume> audio;
                    DWORD pid = 0;
                    if (FAILED(sessions->GetSession(n, &control)) || FAILED(control.As(&control2)) || FAILED(control2->GetProcessId(&pid)) || pid != GetCurrentProcessId() || FAILED(control.As(&audio))) continue;
                    if (SUCCEEDED(audio->SetMasterVolume(float(qBound(0, volume, 100)) / 100, nullptr)) && SUCCEEDED(audio->SetMute(muted, nullptr))) applied = true;
                }
            }
        }
    }
    if (SUCCEEDED(init)) CoUninitialize();
    return applied;
#else
    Q_UNUSED(volume); Q_UNUSED(muted); return false;
#endif
}
