#include "llannotation.h"
#include "llsharing.h"
#include "llannotationmodel.h"
#include "llremoteinputgate.h"
#include "../backend/nvcomputer.h"
#include "../backend/identitymanager.h"
#include "../streaming/video/overlaymanager.h"
#include <QSslSocket>
#include <QSslConfiguration>
#include <QSslEllipticCurve>
#include <QNetworkProxy>
#include <QThread>
#include <QTimer>
#include <QEventLoop>
#include <QElapsedTimer>
#include <QJsonDocument>
#include <QImage>
#include <QUuid>
#include <QStringList>
#include <atomic>
#include <climits>
#include <mutex>
#include <deque>
#include <cmath>
#include <utility>

namespace LLAnnotation {
namespace {
std::recursive_mutex stateLock;
Document document;
View view;
QString tool = "pan", color = "#ff4d4f", message;
double penWidth = 4;
bool connected = false, dirty = true, panning = false, pointerCaptured = false, hostCaptured = false;
bool toolbarOpen = false;
bool privacyMonitoring = false, privacyAvailable = false, privacyPending = false;
bool virtualPrivacy = false, virtualActive = false, physicalPending = false;
bool refreshAvailable = false;
QString privacyMode = "disabled", privacyError;
int privacyWallpaper = 1;
QJsonObject privacyRequest;
bool sharingAvailable = false, sharingOpen = false;
std::atomic_bool clipboardEnabled{false};
int sharingRequest = 0;
QString sharingError;
Uint32 windowId = 0;

// Sunshine can encode the previous image at its minimum FPS while DXGI
// delivers nothing. Only new capture timestamps produce host latency, and
// static desktops legitimately have none. Never inspect pixels or log input.
std::atomic<uint64_t> renders{0}, captures{0}, motions{0};
int nextWakeId = 0;
// The IPC thread can query the last sample while the channel worker is
// delayed. Both threads need the same monotonic clock for the wake deadline.
qint64 videoTime() {
    static const QElapsedTimer timer = [] { QElapsedTimer t; t.start(); return t; }();
    return timer.elapsed();
}
struct VideoWatch {
    QString state;
    qint64 sampled = 0, watchUntil = 0;
    int wakeId = 0;
    uint64_t rendered = 0, captured = 0, moved = 0;
    int missing = 0, repeated = 0, good = 0;
    bool retried = false;
    bool physicalRefresh = false;
    VideoAction action = VideoAction::None;

    void request(VideoAction next) {
        action = next;
        SDL_Event event{};
        event.type = SDL_USEREVENT;
        event.user.code = VideoEvent;
        event.user.windowID = windowId;
        if (windowId) SDL_PushEvent(&event);
    }
    void start(qint64 now, bool reset, int wake = 0) {
        *this = {};
        state = "checking";
        sampled = now;
        wakeId = wake;
        if (wakeId) watchUntil = now + 15000;
        rendered = renders.load();
        captured = captures.load();
        moved = motions.load();
        retried = reset;
        request(reset ? VideoAction::Reset : VideoAction::Keyframe);
    }
    bool noFramesAfterWake(qint64 now) const {
        // A single new frame between the last sample and the IPC recheck
        // vetoes a disruptive restart. Repeated images alone are ambiguous.
        return wakeId && retried && state == "stalled" && missing >= 8 &&
            now <= watchUntil && renders.load() == rendered;
    }
    void resumeAfterRefresh(qint64 now) {
        // Wait for actual rendering after the mode set. Never re-arm the
        // host request, even if it was declined or the reply arrived late.
        physicalRefresh = false;
        watchUntil = qMin(watchUntil + 10000, now + 12000);
        sampled = now;
        missing = repeated = good = 0;
        state = "resetting";
        if (now <= watchUntil) request(VideoAction::Keyframe);
    }
    bool tick(qint64 now, bool off, bool canRefresh) {
        // The physical display may initially render and then freeze when the
        // adapter disappears. Keep sampling briefly after hiding "checking".
        if ((state.isEmpty() && (!wakeId || now > watchUntil)) ||
            state == "refreshing" || now - sampled < 750) return false;
        sampled = now;
        const auto frames = renders.load(), stamps = captures.load(), moves = motions.load();
        const bool fresh = stamps != captured;
        const bool advanced = frames != rendered;
        missing = advanced ? 0 : missing + 1;
        // Only suspect duplicated images if this stream has previously
        // supplied timestamps and the user is actively moving the mouse.
        repeated = (off || wakeId) && stamps && !fresh && moves != moved ? repeated + 1 : 0;
        rendered = frames;
        captured = stamps;
        moved = moves;
        if (advanced && !repeated) {
            if (++good >= 2 && (state != "stalled" || fresh || !stamps || wakeId)) {
                state = off ? "rendering" : QString();
            }
        } else good = 0;
        if (missing < 4 && repeated < 4) return false;
        if (wakeId && retried && now <= watchUntil && missing >= 4) {
            if (physicalRefresh && canRefresh && renders.load() == rendered) {
                physicalRefresh = false;
                state = "refreshing";
                return true;
            }
            if (missing < 8) {
                if (missing == 4) request(VideoAction::Keyframe);
                return false;
            }
        }
        if (retried || (wakeId && now > watchUntil)) {
            state = "stalled";
            return false;
        }
        if (off && canRefresh) {
            state = "refreshing";
            return true;
        }
        const auto deadline = watchUntil;
        const bool refresh = physicalRefresh;
        start(now, true, wakeId);
        physicalRefresh = refresh;
        watchUntil = deadline;
        if (wakeId) state = "resetting";
        return false;
    }
} video;

QString privacyMessage(const QString& error) {
    if (error == "localRelease") return QStringLiteral("被控端已紧急解除隐私屏。");
    if (error == "power") return QStringLiteral("显示器未确认 DDC/CI 待机，可选择壁纸模式。");
    if (error == "virtualFailed") return QStringLiteral("未确认仅虚拟屏可用，隐私屏已解除。请检查被控端显示。");
    if (error == "physicalPending") return QStringLiteral("实体屏尚未确认可用，已解除输入保护。可重试开启显示器。");
    if (error == "wakeFirst") return QStringLiteral("请先开启显示器，再应用壁纸保护。");
    if (error == "refreshFailed") return QStringLiteral("虚拟屏刷新未确认。可重试或开启显示器。");
    if (error == "encoderFailed") return QStringLiteral("切屏后编码失败，隐私屏已解除。请在被控端重启接受控制。");
    if (error == "encoderStalled") return QStringLiteral("切屏后编码失败，请暂停操作。可开启显示器恢复。");
    if (error == "capture") return QStringLiteral("Windows 未确认壁纸可从串流采集中排除。");
    if (error == "display") return QStringLiteral("被控端的显示布局已变化。");
    if (error == "wallpaper") return QStringLiteral("被控端无法读取此内置壁纸。");
    if (error == "input") return QStringLiteral("被控端无法启用本地键鼠保护。");
    if (error == "digitizer") return QStringLiteral("被控端有触控或数位笔设备，当前无法保护这类输入。");
    if (error == "touchScreen") return QStringLiteral("被控端使用旧版触控检测，请更新并重启被控端。");
    if (error == "digitizerRead") return QStringLiteral("被控端读取触控设备标识失败，隐私屏未生效。请稍后重试。");
    if (error == "digitizerMismatch") return QStringLiteral("被控端的虚拟触控设备标识不匹配，隐私屏未生效。");
    if (error == "touchHid") return QStringLiteral("被控端有无法隔离的 HID 触摸屏，隐私屏未生效。");
    if (error == "touchOther") return QStringLiteral("被控端有未识别的触控输入源，隐私屏未生效。");
    if (error == "penDevice") return QStringLiteral("被控端检测到无法隔离的数位笔输入，隐私屏未生效。");
    if (error == "touchPad") return QStringLiteral("被控端检测到无法隔离的触摸板手势，隐私屏未生效。");
    if (error == "digitizerUnknown") return QStringLiteral("无法确认被控端触控设备状态，隐私屏未生效。");
    if (error == "restore") return QStringLiteral("屏幕唤醒未确认，可使用显示器的电源按钮。");
    if (error == "busy") return QStringLiteral("另一条连接正在使用被控端的隐私屏。");
    if (error == "disabled") return QStringLiteral("被控端还未提供隐私屏，请更新并重启两端完整程序。");
    if (error == "inactive") return QStringLiteral("被控端当前未确认唯一的远控串流。");
    return error.isEmpty() ? QString() : QStringLiteral("被控端拒绝了隐私屏设置。");
}
QByteArray mouseFocusClickthrough;
QString connectionPhase = "idle";
QString strokeId;
QJsonArray pendingPoints;
QPointF lastPointer;
std::deque<QJsonObject> commands;
int streamWidth = 1920, streamHeight = 1080, outputWidth = 0, outputHeight = 0;
Uint64 lastSurfaceAt = 0;
QThread* worker = nullptr;
std::atomic<bool> stopping{false};
std::atomic<bool> reconnectRequested{false};
std::atomic<uint64_t> revision{1};

double aspect() { return double(streamWidth) / streamHeight; }
void flushPoints() {
    if (!pendingPoints.isEmpty() && !strokeId.isEmpty()) {
        commands.push_back({{"op", "points"}, {"id", strokeId}, {"points", pendingPoints}});
        pendingPoints = {};
    }
}
void endStroke() {
    flushPoints();
    if (!strokeId.isEmpty()) commands.push_back({{"op", "end"}, {"id", strokeId}});
    if (pointerCaptured) { SDL_CaptureMouse(SDL_FALSE); pointerCaptured = false; }
    strokeId.clear(); panning = false;
}
void setToolbarOpen(bool open) {
    if (toolbarOpen == open) return;
    endStroke();
    if (open) {
        tool = connected ? "pen" : "pan";
        mouseFocusClickthrough = QByteArray(SDL_GetHint(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH));
        SDL_SetHint(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, "1");
    } else if (mouseFocusClickthrough.isNull()) {
        SDL_ResetHint(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH);
    } else {
        SDL_SetHint(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, mouseFocusClickthrough.constData());
    }
    toolbarOpen = open;
}
bool editStrokes(const QString& action) {
    if (!connected) return false;
    endStroke();
    commands.push_back({{"op", action}});
    return true;
}
void disconnected(const QString& reason, const QString& phase = "failed") {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    connected = false; tool = "pan"; strokeId.clear(); pendingPoints = {};
    privacyAvailable = privacyPending = virtualPrivacy = virtualActive = physicalPending = false;
    refreshAvailable = false;
    video = {};
    privacyMode = "disabled"; privacyRequest = {};
    privacyError = privacyMonitoring
        ? (reason.isEmpty() ? QStringLiteral("隐私屏连接已关闭，正在尝试恢复。") : QString(reason).replace(QStringLiteral("标注"), QStringLiteral("隐私屏")))
        : QString();
    commands.clear(); document.clear(); dirty = true; message = reason; connectionPhase = phase;
    redraw();
}
void progress(const QString& phase, const QString& text) {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    connectionPhase = phase; message = text;
}
bool annotationAddress(const NvAddress& discovered, NvAddress& selected) {
    const auto explicitEndpoint = qgetenv("LLREMOTE_ANNOTATION_ENDPOINT");
    if (explicitEndpoint.isEmpty()) { selected = discovered; return !selected.isNull() && selected.port() > 0 && selected.port() <= 65535 - PortOffset; }
    QJsonParseError error;
    const auto parsed = QJsonDocument::fromJson(explicitEndpoint, &error);
    const auto endpoint = parsed.object();
    const auto host = endpoint["address"].toString();
    const auto port = endpoint["httpPort"];
    if (error.error != QJsonParseError::NoError || !parsed.isObject() || host.isEmpty() || host.size() > 253 ||
        host != host.trimmed() || host.contains(QChar('\0')) || host.contains('\n') || host.contains('\r') ||
        !port.isDouble() || port.toDouble() < 1 || port.toDouble() > 65535 - PortOffset ||
        std::floor(port.toDouble()) != port.toDouble()) return false;
    selected = NvAddress(host, quint16(port.toInt()));
    return true;
}
// Some paths close the connection on a large TLS ClientHello. Keep TLS 1.3,
// both identities and the pin, but offer a single conventional key share.
QSslConfiguration compactHandshake(QSslConfiguration ssl) {
    const auto curve = QSslEllipticCurve::fromShortName("prime256v1");
    if (curve.isValid()) ssl.setEllipticCurves({curve});
    return ssl;
}
void network(NvAddress address, QString expectedHost, QSslCertificate pinned, QSslConfiguration ssl, bool hostAudio) {
    QSslSocket socket; socket.setProxy(QNetworkProxy::NoProxy);
    socket.setSslConfiguration(ssl); socket.setReadBufferSize(MaxMessageBytes + 1);
    QEventLoop loop; QTimer timer; QElapsedTimer clock; clock.start();
    QByteArray buffer;
    QString owner;
    qint64 nextInput = 1, nextOutput = 1, lastReceived = 0, lastAttempt = -3000, lastPing = 0, privacySent = -1;
    bool ready = false, compact = false, retryCompact = false, attemptFailed = false;
    bool wakeRequested = false;
    bool peerClipboard = false;
    qint64 privacyTimeout = 10000;
    qint64 nextClipboard = 0;
    auto policy = [&](const QJsonObject& packet) {
        const auto permissions = packet["sharingPolicy"].toObject();
        peerClipboard = permissions["clipboard"].toBool();
        sharingAvailable = permissions["files"].toBool();
        sharingError = sharingAvailable ? QString() : permissions["sharingV2"].toBool()
            ? QStringLiteral("请确认被控端已开启「接受文件传输」，并等待远控连接就绪。")
            : QStringLiteral("文件传输需要两端更新到 v8 或更高版本。");
    };
    QString attemptPhase = "tcp";
    const auto host = address.address().contains(':') ? "[" + address.address() + "]" : address.address();
    const auto endpoint = QStringLiteral("%1:%2").arg(host).arg(address.port() + PortOffset);
    const auto reportProgress = [&](const QString& phase, const QString& text) {
        attemptPhase = phase;
        std::lock_guard<std::recursive_mutex> guard(stateLock);
        // Keep the last failure visible during automatic retries. An explicit
        // retry or successful ready response starts a new visible status.
        if (connectionPhase != "failed") progress(phase, text);
    };
    const auto write = [&](QJsonObject command, bool hello = false) {
        if (!socket.isEncrypted() || socket.bytesToWrite() > 256 * 1024) { socket.abort(); return; }
        command["version"] = 1; command["seq"] = double(hello ? 0 : nextOutput++);
        socket.write(QJsonDocument(command).toJson(QJsonDocument::Compact) + '\n');
    };
    QObject::connect(&socket, qOverload<const QList<QSslError>&>(&QSslSocket::sslErrors), &socket, [&](const QList<QSslError>& errors) {
        if (!pinned.isNull() && socket.peerCertificate().toDer() == pinned.toDer()) socket.ignoreSslErrors(errors);
        else {
            attemptFailed = true;
            disconnected(QStringLiteral("标注服务证书与已配对主机不一致，请核对被控端的 Sunshine 配对。"));
        }
    });
    QObject::connect(&socket, &QSslSocket::connected, &socket, [&] {
        reportProgress("tls", QStringLiteral("标注端口已连接，正在验证配对证书…"));
    });
    QObject::connect(&socket, &QSslSocket::encrypted, &socket, [&] {
        if (socket.peerCertificate().toDer() != pinned.toDer()) { disconnected(QStringLiteral("标注服务证书与已配对主机不一致。")); socket.abort(); return; }
        reportProgress("hello", QStringLiteral("配对证书已验证，正在等待标注服务确认…"));
        write({{"op", "hello"}, {"host", expectedHost}, {"session", owner},
               {"dynamicOutput", true}, {"virtualPrivacy", true}, {"hostAudio", hostAudio}}, true);
    });
    QObject::connect(&socket, &QSslSocket::disconnected, &socket, [&] {
        ready = false; buffer.clear(); privacySent = -1; wakeRequested = false;
        LLSharing::closeClient();
        std::lock_guard<std::recursive_mutex> guard(stateLock);
        sharingAvailable = sharingOpen = false; sharingRequest = 0;
        if (!attemptFailed && connectionPhase != "failed") {
            const bool wanted = LLRemoteInput::watching.load() || privacyMonitoring;
            const auto reason = attemptPhase == "hello"
                ? QStringLiteral("被控端未确认配对身份或会话协议（TCP %1）。").arg(address.port() + PortOffset)
                : QStringLiteral("标注连接已断开，正在等待重试（TCP %1）。").arg(address.port() + PortOffset);
            disconnected(wanted ? reason : QString(), wanted ? "failed" : "idle");
        }
    });
    QObject::connect(&socket, &QSslSocket::errorOccurred, &socket, [&](QAbstractSocket::SocketError error) {
        ready = false;
        if (attemptFailed) return;
        attemptFailed = true;
        if (error == QAbstractSocket::RemoteHostClosedError && attemptPhase == "tls" &&
            !compact && socket.peerCertificate().isNull()) {
            retryCompact = true;
            return;
        }
        QString reason;
        switch (error) {
        case QAbstractSocket::ConnectionRefusedError: reason = QStringLiteral("被控端拒绝标注连接，请在被控端重试标注服务。"); break;
        case QAbstractSocket::HostNotFoundError: reason = QStringLiteral("无法解析被控端标注地址，请核对当前组网地址。"); break;
        case QAbstractSocket::SslHandshakeFailedError: reason = QStringLiteral("标注配对证书验证失败，请核对被控端 Sunshine 和当前配对身份。"); break;
        case QAbstractSocket::RemoteHostClosedError:
            if (attemptPhase == "tls")
                reason = QStringLiteral("被控端在配对证书握手期间关闭了连接。");
            else if (attemptPhase == "hello")
                reason = QStringLiteral("被控端在确认配对身份或会话协议期间关闭了连接。");
            else
                reason = QStringLiteral("对端关闭了标注连接。");
            break;
        default: reason = QStringLiteral("标注网络连接失败，请检查被控端服务与标注端口。"); break;
        }
        if (compact && attemptPhase == "tls" && error == QAbstractSocket::RemoteHostClosedError)
            reason = QStringLiteral("被控端在两次握手中均关闭了连接，请核对被控端的隐私通道日志。");
        disconnected(reason + QStringLiteral("（TCP %1，网络错误 %2）").arg(endpoint).arg(int(error)));
    });
    QObject::connect(&socket, &QSslSocket::readyRead, &socket, [&] {
        if (!socket.isEncrypted()) { socket.abort(); return; }
        while (socket.bytesAvailable()) {
            buffer += socket.read(MaxMessageBytes + 1 - buffer.size());
            int newline;
            while ((newline = buffer.indexOf('\n')) >= 0) {
                QJsonParseError error;
                const auto parsed = QJsonDocument::fromJson(buffer.left(newline), &error);
                buffer.remove(0, newline + 1);
                const auto packet = parsed.object();
                if (error.error != QJsonParseError::NoError || !parsed.isObject() || packet["version"] != QJsonValue(1)) { socket.abort(); return; }
                lastReceived = clock.elapsed();
                if (!ready) {
                    if (packet["op"] == QJsonValue("rejected") && packet["seq"] == QJsonValue(0) &&
                        packet["reason"] == QJsonValue("pairingRequired")) {
                        attemptFailed = true;
                        disconnected(QStringLiteral("被控端未接受当前 Sunshine 配对证书（TCP %1）。").arg(endpoint));
                        socket.abort(); return;
                    }
                    if (packet["op"] != QJsonValue("ready") || packet["seq"] != QJsonValue(0) || packet["session"] != QJsonValue(owner) || !validId(packet["owner"].toString()) || packet["host"].toString().compare(expectedHost, Qt::CaseInsensitive) != 0) { socket.abort(); return; }
                    ready = true;
                    const auto renderMode = packet["renderMode"].toString("local");
                    if (renderMode != "local" && renderMode != "captured") { socket.abort(); return; }
                    {
                        std::lock_guard<std::recursive_mutex> guard(stateLock);
                        connected = packet["annotationAvailable"].toBool(true);
                        connectionPhase = "ready";
                        hostCaptured = renderMode == "captured";
                        message = connected ? QString() : QStringLiteral("被控端当前显示输出无法提供标注窗口。");
                        document.clear(); dirty = true;
                        policy(packet);
                        privacyAvailable = packet["privacyScreen"].toBool();
                        virtualPrivacy = privacyAvailable && packet["virtualPrivacy"].toBool();
                        refreshAvailable = virtualPrivacy && packet["refreshAvailable"].toBool();
                        virtualActive = virtualPrivacy && packet["virtualActive"].toBool();
                        physicalPending = false;
                        privacyError = privacyAvailable ? QString() : privacyMessage("disabled");
                        if (!privacyAvailable) {
                            privacyPending = false;
                            privacyRequest = {};
                        }
                    }
                    attemptPhase = "ready";
                    redraw(); continue;
                }
                if (!packet["seq"].isDouble() || packet["seq"].toDouble() != double(nextInput++)) { socket.abort(); return; }
                const auto op = packet["op"].toString();
                std::lock_guard<std::recursive_mutex> guard(stateLock);
                if (op == "pong") {
                    policy(packet);
                    if (virtualPrivacy && packet["virtualActive"].isBool()) {
                        const bool active = packet["virtualActive"].toBool();
                        if (physicalPending && virtualActive && !active && !privacyPending) {
                            physicalPending = false;
                            privacyError.clear();
                        }
                        virtualActive = active;
                        if (active && video.wakeId) video = {};
                    }
                    continue;
                }
                if (op == "annotationDisplay") {
                    const auto mode = packet["renderMode"].toString();
                    if ((mode != "local" && mode != "captured") || !packet["available"].isBool()) { socket.abort(); return; }
                    connected = packet["available"].toBool();
                    hostCaptured = mode == "captured";
                    message = connected ? QString() : QStringLiteral("被控端当前显示输出无法提供标注窗口。");
                    dirty = true;
                    redraw();
                    continue;
                }
                if (op == "privacyStatus") {
                    const auto mode = packet["mode"].toString();
                    const auto wallpaper = packet["wallpaper"].toInt();
                    if ((mode != "disabled" && mode != "wallpaper" && mode != "off") ||
                        wallpaper < 1 || wallpaper > 13) { socket.abort(); return; }
                    const bool wasOff = privacyMode == "off";
                    const bool refreshed = video.state == "refreshing";
                    privacyMode = mode;
                    privacyWallpaper = wallpaper;
                    privacyPending = false;
                    privacySent = -1;
                    privacyError = privacyMessage(packet["error"].toString());
                    physicalPending = virtualPrivacy && packet["error"] == QJsonValue("physicalPending");
                    if (refreshed && video.wakeId && virtualPrivacy && !virtualActive && mode == "disabled" &&
                        (privacyError.isEmpty() || packet["error"] == QJsonValue("refreshFailed"))) {
                        privacyError.clear();
                        video.resumeAfterRefresh(videoTime());
                        continue;
                    }
                    video = {};
                    if (virtualPrivacy && mode == "off") {
                        virtualActive = true;
                        video.start(videoTime(), refreshed);
                    } else if (virtualPrivacy && mode == "disabled" && privacyError.isEmpty() && (wasOff || wakeRequested)) {
                        virtualActive = false;
                        // Never use an old successful wake to restart a later
                        // stream, or treat an emergency release as a wake.
                        if (nextWakeId == INT_MAX) nextWakeId = 0;
                        video.start(videoTime(), false, ++nextWakeId);
                        video.physicalRefresh = packet["refreshPhysical"].toBool();
                    }
                    wakeRequested = false;
                    continue;
                }
                if (op == "error") {
                    // Use a fixed local message; don't surface arbitrary remote text.
                    message = QStringLiteral("标注被拒绝或已达上限，请清空后重试。");
                    tool = "pan"; strokeId.clear(); pendingPoints = {}; commands.clear();
                } else if (!document.apply(packet["owner"].toString(), packet)) { socket.abort(); return; }
                dirty = true; redraw();
            }
            if (buffer.size() > MaxMessageBytes) { socket.abort(); return; }
        }
    });
    QObject::connect(&timer, &QTimer::timeout, &timer, [&] {
        if (stopping.load() || QThread::currentThread()->isInterruptionRequested()) { socket.abort(); loop.quit(); return; }
        { std::lock_guard<std::recursive_mutex> guard(stateLock); if (dirty) redraw(); }
        if (reconnectRequested.exchange(false)) {
            socket.abort(); lastAttempt = -3000; retryCompact = false;
            if (LLRemoteInput::watching.load()) progress("tcp", QStringLiteral("正在重新连接被控端标注服务…"));
        }
        bool monitorPrivacy;
        { std::lock_guard<std::recursive_mutex> guard(stateLock); monitorPrivacy = privacyMonitoring; }
        if (!LLRemoteInput::watching.load() && !monitorPrivacy) { if (socket.state() != QAbstractSocket::UnconnectedState) socket.abort(); return; }
        if (socket.state() == QAbstractSocket::UnconnectedState && (retryCompact || clock.elapsed() - lastAttempt >= 3000)) {
            compact = retryCompact;
            retryCompact = attemptFailed = false;
            socket.setSslConfiguration(compact ? compactHandshake(ssl) : ssl);
            lastAttempt = clock.elapsed(); lastReceived = clock.elapsed(); nextInput = nextOutput = 1; ready = false; buffer.clear();
            owner = QUuid::createUuid().toString(QUuid::WithoutBraces);
            reportProgress("tcp", QStringLiteral("正在连接被控端标注端口 TCP %1…").arg(address.port() + PortOffset));
            socket.connectToHostEncrypted(address.address(), quint16(address.port() + PortOffset));
        }
        if (socket.state() != QAbstractSocket::UnconnectedState && clock.elapsed() - lastReceived > 10000) {
            const auto reason = ready ? QStringLiteral("标注心跳超时") : attemptPhase == "tls" ? QStringLiteral("标注配对证书握手超时") : attemptPhase == "hello" ? QStringLiteral("标注服务确认超时") : QStringLiteral("无法连接被控端标注端口");
            disconnected(reason + QStringLiteral("（TCP %1，已等待 10 秒），请检查被控端服务后重试。").arg(endpoint));
            socket.abort(); return;
        }
        if (privacySent >= 0 && clock.elapsed() - privacySent > privacyTimeout) {
            disconnected(QStringLiteral("被控端确认隐私屏超时，正在释放本次保护。"));
            socket.abort(); privacySent = -1; return;
        }
        if (!ready) return;
        int request;
        {
            std::lock_guard<std::recursive_mutex> guard(stateLock);
            request = sharingRequest;
            sharingRequest = 0;
            if (request > 0) sharingOpen = true;
        }
        LLSharing::tick();
        const bool watching = LLRemoteInput::watching.load();
        auto launch = [&](bool clipboard) {
            LLSharing::launch({{"host", expectedHost}, {"address", address.address()},
                {"port", address.port() + PortOffset}, {"session", owner}, {"clipboard", clipboard},
                {"certificate", QString::fromLatin1(pinned.toDer().toBase64())}});
        };
        if (watching && (LLSharing::running() || LLSharing::clipboardRunning())) {
            write({{"op", "endSharing"}});
            LLSharing::closeClient();
        } else if (!watching) {
            if (request < 0 || !sharingAvailable) LLSharing::closeFiles();
            else if (request > 0) launch(false);
            if (!peerClipboard || !clipboardEnabled.load()) LLSharing::closeClipboard();
            else if (!LLSharing::clipboardRunning() && clock.elapsed() >= nextClipboard) {
                nextClipboard = clock.elapsed() + 3500;
                launch(true);
            }
        }
        {
            std::lock_guard<std::recursive_mutex> guard(stateLock);
            sharingOpen = LLSharing::running();
            if (sharingAvailable) sharingError = LLSharing::lastError();
        }
        if (clock.elapsed() - lastPing >= 3000) { write({{"op", "ping"}}); lastPing = clock.elapsed(); }
        std::deque<QJsonObject> pending;
        {
            std::lock_guard<std::recursive_mutex> guard(stateLock);
            flushPoints(); pending.swap(commands);
            if (privacyAvailable && !privacyPending && video.tick(videoTime(), privacyMode == "off", refreshAvailable)) {
                privacyPending = true;
                privacyRequest = {{"op", "privacyScreen"}, {"mode", video.wakeId ? "refreshPhysical" : "refresh"},
                                  {"wallpaper", privacyWallpaper}};
            }
            if (privacyAvailable && !privacyRequest.isEmpty()) {
                wakeRequested = privacyRequest["mode"] == QJsonValue("wake");
                privacyTimeout = virtualPrivacy && privacyRequest["mode"] != QJsonValue("wallpaper") ? 45000 : 10000;
                pending.push_back(privacyRequest); privacyRequest = {}; privacySent = clock.elapsed();
            }
        }
        for (const auto& command : pending) write(command);
    });
    timer.start(20); loop.exec();
    // QThread::quit can end this loop before the timer aborts the socket.
    // Disconnect callbacks while their captured stack state still exists.
    timer.stop(); QObject::disconnect(&socket, nullptr, nullptr, nullptr); socket.abort();
    LLSharing::closeClient();
}
}

void frameRendered() { renders.fetch_add(1, std::memory_order_relaxed); }
void frameCaptured() { captures.fetch_add(1, std::memory_order_relaxed); }
void mouseMoved() { motions.fetch_add(1, std::memory_order_relaxed); }
VideoAction takeVideoAction(Uint32 window) {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (stopping.load() || !window || window != windowId) return VideoAction::None;
    const auto action = std::exchange(video.action, VideoAction::None);
    if (video.wakeId && videoTime() > video.watchUntil) return VideoAction::None;
    return action;
}
void redraw() {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    dirty = true;
    SDL_Event event{}; event.type = SDL_USEREVENT; event.user.code = EventCode; event.user.windowID = windowId;
    if (windowId) SDL_PushEvent(&event);
}
void prepareHostDisplay(NvComputer* computer) {
    if (qEnvironmentVariableIsEmpty("LLREMOTE_ANNOTATION_ENDPOINT") || !computer ||
        computer->serverCert.isNull() || !validId(computer->uuid)) return;
    NvAddress address;
    if (!annotationAddress(computer->activeAddress, address)) return;

    QSslSocket socket;
    socket.setProxy(QNetworkProxy::NoProxy);
    socket.setReadBufferSize(MaxMessageBytes + 1);
    const auto pin = computer->serverCert;
    auto ssl = IdentityManager::get()->getSslConfig();
    ssl.setProtocol(QSsl::TlsV1_2OrLater);
    ssl.setPeerVerifyMode(QSslSocket::VerifyPeer);
    ssl.setCaCertificates({pin});
    socket.setSslConfiguration(ssl);
    bool receivedCertificate = false;
    QObject::connect(&socket, qOverload<const QList<QSslError>&>(&QSslSocket::sslErrors), &socket,
        [&](const QList<QSslError>& errors) {
            receivedCertificate = true;
            if (socket.peerCertificate().toDer() == pin.toDer()) socket.ignoreSslErrors(errors);
        });
    socket.connectToHostEncrypted(address.address(), quint16(address.port() + PortOffset));
    if (!socket.waitForEncrypted(900)) {
        if (receivedCertificate || !socket.peerCertificate().isNull() ||
            socket.error() != QAbstractSocket::RemoteHostClosedError) return;
        socket.abort();
        socket.setSslConfiguration(compactHandshake(ssl));
        socket.connectToHostEncrypted(address.address(), quint16(address.port() + PortOffset));
        if (!socket.waitForEncrypted(900)) return;
    }
    if (socket.peerCertificate().toDer() != pin.toDer()) return;
    const auto write = [&](const QJsonObject& packet) {
        socket.write(QJsonDocument(packet).toJson(QJsonDocument::Compact) + '\n');
        socket.flush();
    };
    const auto read = [&](int timeout) -> QJsonObject {
        QElapsedTimer time; time.start();
        while (!socket.canReadLine()) {
            const qint64 remaining = timeout - time.elapsed();
            if (remaining <= 0 || !socket.waitForReadyRead(int(remaining))) return {};
        }
        return QJsonDocument::fromJson(socket.readLine(MaxMessageBytes + 1)).object();
    };
    const auto session = QUuid::createUuid().toString(QUuid::WithoutBraces);
    write({{"version", 1}, {"seq", 0}, {"op", "hello"}, {"host", computer->uuid}, {"session", session}, {"dynamicOutput", true}});
    const auto ready = read(900);
    if (ready["version"] != QJsonValue(1) || ready["op"] != QJsonValue("ready") || ready["seq"] != QJsonValue(0) ||
        ready["session"] != QJsonValue(session) || ready["host"].toString().compare(computer->uuid, Qt::CaseInsensitive) != 0 ||
        !ready["displayPreflight"].toBool()) return;
    write({{"version", 1}, {"seq", 1}, {"op", "prepareDisplay"},
           {"recovering", qgetenv("LLREMOTE_DISPLAY_RECOVERY") == "1"}});
    QElapsedTimer deadline; deadline.start();
    while (deadline.elapsed() < 25000) {
        const auto response = read(int(25000 - deadline.elapsed()));
        if (response.isEmpty() || response["op"] == QJsonValue("displayPrepared")) return;
    }
}
void startSession(NvComputer* computer, SDL_Window* window, int width, int height, bool hostAudio) {
    stopSession();
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    streamWidth = width; streamHeight = height; windowId = SDL_GetWindowID(window);
    view.reset(); ++revision; outputWidth = outputHeight = 0; dirty = true; lastSurfaceAt = 0;
    message = QStringLiteral("正在准备标注连接…"); connectionPhase = "preparing"; stopping.store(false); reconnectRequested.store(false);
    if (!computer || computer->serverCert.isNull() || !validId(computer->uuid)) {
        message = QStringLiteral("此主机尚未提供受信任的标注连接。"); connectionPhase = "failed"; return;
    }
    NvAddress address;
    if (!annotationAddress(computer->activeAddress, address)) {
        message = QStringLiteral("本次连接的标注地址或端口无效，请重新建立连接。"); connectionPhase = "failed"; return;
    }
    const auto uuid = computer->uuid;
    const auto certificate = computer->serverCert;
    auto ssl = IdentityManager::get()->getSslConfig();
    ssl.setProtocol(QSsl::TlsV1_2OrLater); ssl.setPeerVerifyMode(QSslSocket::VerifyPeer);
    ssl.setCaCertificates({certificate});
    worker = QThread::create([address, uuid, certificate, ssl, hostAudio] { network(address, uuid, certificate, ssl, hostAudio); });
    privacyMonitoring = !qEnvironmentVariableIsEmpty("LLREMOTE_ANNOTATION_ENDPOINT");
    worker->start();
}
void stopSession() {
    // Don't wait while holding the shared document lock; network callbacks use it.
    stopping.store(true);
    if (worker) { worker->requestInterruption(); worker->quit(); worker->wait(); delete worker; worker = nullptr; }
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    setToolbarOpen(false);
    windowId = 0; connected = false; dirty = true; panning = false; hostCaptured = false;
    clipboardEnabled.store(false);
    sharingRequest = 0; sharingOpen = sharingAvailable = false; sharingError.clear();
    privacyMonitoring = privacyAvailable = privacyPending = virtualPrivacy = virtualActive = physicalPending = false;
    refreshAvailable = false;
    video = {};
    captures.store(0);
    privacyMode = "disabled"; privacyError.clear(); privacyWallpaper = 1; privacyRequest = {};
    if (pointerCaptured) { SDL_CaptureMouse(SDL_FALSE); pointerCaptured = false; }
    document.clear(); commands.clear(); pendingPoints = {}; strokeId.clear();
    view.reset(); ++revision; tool = "pan"; message.clear(); connectionPhase = "idle";
}
void viewingChanged(bool enabled) {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (enabled && sharingAvailable) sharingRequest = -1;
    if (!enabled) setToolbarOpen(false);
    endStroke(); tool = "pan"; view.reset(); ++revision; dirty = true;
    if (!enabled) {
        document.clear(); commands.clear(); pendingPoints = {};
        if (privacyMonitoring) {
            if (connected) commands.push_back({{"op", "clear"}});
        } else { connected = false; reconnectRequested.store(true); connectionPhase = "idle"; message.clear(); }
    }
    else if (!connected && !privacyAvailable) { progress("tcp", QStringLiteral("正在连接被控端标注服务…")); reconnectRequested.store(true); }
    redraw();
}
void setClipboardEnabled(bool enabled) { clipboardEnabled.store(enabled); }
QJsonObject sharingStatus() {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    return {{"available", sharingAvailable}, {"open", sharingOpen || sharingRequest > 0}, {"error", sharingError}};
}
bool applySharing(bool open) {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (!worker || LLRemoteInput::watching.load() || !sharingAvailable) return false;
    sharingRequest = open ? 1 : -1;
    return true;
}
QJsonObject privacyStatus() {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    const auto warning = video.state == "stalled" && privacyError.isEmpty()
        ? QStringLiteral("未确认画面更新，请暂停键鼠操作。") : privacyError;
    return {{"available", privacyAvailable}, {"pending", privacyPending}, {"mode", privacyMode},
        {"virtualPrivacy", virtualPrivacy}, {"virtualActive", virtualActive}, {"physicalPending", physicalPending},
        {"wakeId", video.wakeId}, {"noFramesAfterWake", video.noFramesAfterWake(videoTime())},
        {"refreshAvailable", refreshAvailable}, {"videoState", video.state.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(video.state)},
        {"wallpaper", privacyWallpaper}, {"error", warning}};
}

bool applyPrivacy(const QJsonObject& patch) {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    const auto mode = patch["mode"].toString();
    if (!worker) {
        privacyError = message.isEmpty() ? QStringLiteral("当前串流没有可用的隐私屏会话。") : QString(message).replace(QStringLiteral("标注"), QStringLiteral("隐私屏"));
        return true;
    }
    if (mode == "query" || mode == "retry") {
        privacyMonitoring = true;
        if (mode == "retry" && !privacyAvailable && !privacyPending) {
            privacyError.clear();
            reconnectRequested.store(true);
        }
        return true;
    }
    const auto wallpaper = patch["wallpaper"].toInt();
    if (privacyPending || wallpaper < 1 || wallpaper > 13 ||
        (mode != "disabled" && mode != "wallpaper" && mode != "off" && !(mode == "wake" && virtualPrivacy) &&
         !(mode == "refresh" && refreshAvailable && privacyMode == "off"))) return false;
    privacyMonitoring = true;
    if (!privacyAvailable && connected) {
        privacyError = privacyMessage("disabled");
        return true;
    }
    privacyPending = true;
    video = {};
    if (mode == "refresh") video.state = "refreshing";
    privacyError.clear();
    privacyRequest = {{"op", "privacyScreen"}, {"mode", mode}, {"wallpaper", wallpaper}};
    return true;
}

QJsonObject status() {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    return {{"available", connected && LLRemoteInput::watching.load()}, {"toolbarOpen", toolbarOpen}, {"tool", tool}, {"color", color}, {"width", penWidth}, {"zoom", view.zoom},
        {"strokes", document.strokeCount()}, {"message", message}, {"renderMode", hostCaptured ? "captured" : "local"}, {"phase", connectionPhase}};
}
uint64_t viewRevision() { return revision.load(); }
void transformVideoRects(SDL_Rect* src, SDL_Rect* dst, int width, int height) {
    if (!LLRemoteInput::watching.load() || width <= 0 || height <= 0) return;
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (outputWidth != width || outputHeight != height) {
        outputWidth = width; outputHeight = height; view.clamp(width, height, aspect()); dirty = true; redraw();
    }
    const auto rect = view.rectangle(width, height, double(src->w) / src->h);
    const auto clipped = rect.intersected(QRectF(0, 0, width, height));
    const int frameWidth = src->w, frameHeight = src->h;
    // DXVA chroma planes require even source coordinates and extents.
    const int left = qBound(0, int(std::floor((clipped.x() - rect.x()) / rect.width() * frameWidth)) & ~1, frameWidth - 2);
    const int top = qBound(0, int(std::floor((clipped.y() - rect.y()) / rect.height() * frameHeight)) & ~1, frameHeight - 2);
    const int right = qBound(left + 2, int(std::ceil((clipped.right() - rect.x()) / rect.width() * frameWidth)) & ~1, frameWidth);
    const int bottom = qBound(top + 2, int(std::ceil((clipped.bottom() - rect.y()) / rect.height() * frameHeight)) & ~1, frameHeight);
    *src = {left, top, right - left, bottom - top};
    *dst = {int(std::round(clipped.x())), int(std::round(clipped.y())), qMax(1, int(std::round(clipped.width()))), qMax(1, int(std::round(clipped.height())))};
}
void refresh(SDL_Window* window, Overlay::OverlayManager& overlay) {
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (!dirty || !window) return;
    if (!connected && pointerCaptured && !panning) { SDL_CaptureMouse(SDL_FALSE); pointerCaptured = false; }
    if (!LLRemoteInput::watching.load() || document.empty() || hostCaptured) { dirty = false; overlay.setOverlayPixels(Overlay::OverlayAnnotation, nullptr); return; }
    const auto now = SDL_GetTicks64();
    if (now - lastSurfaceAt < 20) return;
    lastSurfaceAt = now; dirty = false;
    int width = outputWidth, height = outputHeight;
    if (width <= 0 || height <= 0) SDL_GetWindowSize(window, &width, &height);
    if (width <= 0 || height <= 0 || width > 8192 || height > 8192) return;
    // Keep pen texture uploads bounded on 4K/8K screens. Renderers stretch this
    // alpha surface to their actual viewport; geometry remains normalized.
    const double scale = qMin(1.0, 2048.0 / qMax(width, height));
    width = qMax(1, int(width * scale)); height = qMax(1, int(height * scale));
    auto surface = SDL_CreateRGBSurfaceWithFormat(0, width, height, 32, SDL_PIXELFORMAT_ARGB8888);
    if (!surface) return;
    QImage image(static_cast<uchar*>(surface->pixels), width, height, surface->pitch, QImage::Format_ARGB32);
    image.fill(Qt::transparent);
    QPainter painter(&image); document.paint(painter, view.rectangle(width, height, aspect())); painter.end();
    overlay.setOverlayPixels(Overlay::OverlayAnnotation, surface);
}
bool apply(const QJsonObject& patch, SDL_Window* window, Overlay::OverlayManager& overlay) {
    if (!window || !LLRemoteInput::watching.load()) return false;
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (patch["kind"] == QJsonValue("annotationToolbar")) {
        if (!patch["open"].isBool()) return false;
        setToolbarOpen(patch["open"].toBool());
        return true;
    }
    if (!toolbarOpen) return false;
    int width, height; SDL_GetWindowSize(window, &width, &height);
    const auto action = patch["action"].toString();
    if (patch["kind"] == QJsonValue("view")) {
        if (action == "reset") view.reset();
        else if (action == "zoomIn" || action == "zoomOut") view.zoomAt(action == "zoomIn" ? 1.25 : 0.8, {width / 2.0, height / 2.0}, width, height, aspect());
        else return false;
        endStroke(); ++revision; dirty = true;
    } else if (patch["kind"] == QJsonValue("annotation")) {
        if (action == "retry") {
            endStroke(); disconnected(QStringLiteral("正在重新连接被控端标注服务…"), "tcp"); reconnectRequested.store(true); return true;
        }
        if (action == "clear" || action == "undo") return editStrokes(action);
        if (action != "pen" && action != "pan") return false;
        if (action != "pan" && !connected) return false;
        const auto requestedColor = patch["color"].toString(color);
        const double requestedWidth = patch["width"].toDouble(penWidth);
        const QStringList allowed{"#ff4d4f", "#ffd43b", "#51cf66", "#339af0", "#cc5de8", "#ffffff"};
        if (!allowed.contains(requestedColor) || requestedWidth < 1 || requestedWidth > 12 || !std::isfinite(requestedWidth)) return false;
        endStroke();
        tool = action; color = requestedColor; penWidth = requestedWidth; message.clear();
    } else return false;
    refresh(window, overlay); return true;
}
bool handleEvent(const SDL_Event& event, SDL_Window* window, Overlay::OverlayManager& overlay) {
    if (!window) return false;
    if (event.type == SDL_USEREVENT && event.user.code == EventCode) {
        if (event.user.windowID == SDL_GetWindowID(window)) refresh(window, overlay);
        return true;
    }
    if (event.type == SDL_WINDOWEVENT && (event.window.event == SDL_WINDOWEVENT_SIZE_CHANGED || event.window.event == SDL_WINDOWEVENT_EXPOSED)) {
        std::lock_guard<std::recursive_mutex> guard(stateLock); dirty = true; ++revision; redraw(); return false;
    }
    if (!LLRemoteInput::watching.load()) return false;
    std::lock_guard<std::recursive_mutex> guard(stateLock);
    if (!toolbarOpen) return false;
    int width, height; SDL_GetWindowSize(window, &width, &height);
    const auto point = [&](double x, double y) {
        QPointF normalized;
        if (!view.point({x, y}, width, height, aspect(), normalized)) return;
        if (pendingPoints.size() >= 64) flushPoints();
        pendingPoints.append(QJsonArray{normalized.x(), normalized.y()});
    };
    if (event.type == SDL_MOUSEBUTTONDOWN) {
        if (event.button.button == SDL_BUTTON_RIGHT) { editStrokes("undo"); return true; }
        if (event.button.button != SDL_BUTTON_LEFT) return true;
        endStroke(); lastPointer = {double(event.button.x), double(event.button.y)};
        pointerCaptured = SDL_CaptureMouse(SDL_TRUE) == 0;
        if (tool == "pan") { panning = true; return true; }
        QPointF normalized;
        if (connected && view.point(lastPointer, width, height, aspect(), normalized) && commands.size() < 128) {
            strokeId = QUuid::createUuid().toString(QUuid::WithoutBraces);
            commands.push_back({{"op", "begin"}, {"id", strokeId}, {"color", color}, {"width", penWidth}, {"point", QJsonArray{normalized.x(), normalized.y()}}});
        }
        return true;
    }
    if (event.type == SDL_MOUSEBUTTONUP) {
        if (event.button.button == SDL_BUTTON_LEFT) endStroke();
        return true;
    }
    if (event.type == SDL_MOUSEMOTION) {
        const QPointF now(event.motion.x, event.motion.y);
        if (panning) { view.pan(now - lastPointer, width, height, aspect()); ++revision; dirty = true; refresh(window, overlay); }
        else if (!strokeId.isEmpty() && connected && commands.size() < 128) point(now.x(), now.y());
        lastPointer = now; return true;
    }
    if (event.type == SDL_MOUSEWHEEL) {
        int x, y; SDL_GetMouseState(&x, &y);
        const int amount = event.wheel.direction == SDL_MOUSEWHEEL_FLIPPED ? -event.wheel.y : event.wheel.y;
        endStroke(); view.zoomAt(std::pow(1.15, qBound(-3, amount, 3)), {double(x), double(y)}, width, height, aspect());
        ++revision; dirty = true; refresh(window, overlay); return true;
    }
    if (event.type == SDL_KEYDOWN && event.key.keysym.sym == SDLK_ESCAPE &&
        !(event.key.keysym.mod & (KMOD_CTRL | KMOD_ALT | KMOD_SHIFT | KMOD_GUI))) {
        if (!event.key.repeat) editStrokes("clear");
        return true;
    }
    if (event.type == SDL_WINDOWEVENT && event.window.event == SDL_WINDOWEVENT_FOCUS_LOST) endStroke();
    return false;
}
}
