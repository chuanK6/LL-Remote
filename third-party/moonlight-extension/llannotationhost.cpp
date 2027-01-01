#include "llannotationhost.h"
#include "llannotationmodel.h"
#include "llprivacyscreen.h"
#include "llsharing.h"
#include <QGuiApplication>
#include <QWindow>
#include <QBackingStore>
#include <QScreen>
#include <QtGui/qscreen_platform.h>
#include <QTcpServer>
#include <QSslSocket>
#include <QSslKey>
#include <QSslConfiguration>
#include <QLocalServer>
#include <QLocalSocket>
#include <QJsonDocument>
#include <QFile>
#include <QTimer>
#include <QPointer>
#include <QElapsedTimer>
#include <QUuid>
#include <QNetworkProxy>
#include <memory>
#include <functional>
#include <QThread>
#include <QEventLoop>
#ifdef Q_OS_WIN32
#define NOMINMAX
#include <windows.h>
#endif

namespace LLAnnotation {
namespace {
void channelEvent(const char* code) {
    fprintf(stdout, "LLREMOTE_CHANNEL_%s\n", code);
    fflush(stdout);
}
QJsonObject readState(const QString& path) {
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly) || file.size() > 8 * 1024 * 1024) return {};
    return QJsonDocument::fromJson(file.readAll()).object();
}
QByteArray readPem(const QString& path) {
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly) || file.size() > 65536) return {};
    return file.readAll();
}
bool tokenMatches(const QByteArray& a, const QByteArray& b) {
    if (a.size() != 64 || a.size() != b.size()) return false;
    unsigned char difference = 0;
    for (int i = 0; i < a.size(); ++i) difference |= a[i] ^ b[i];
    return difference == 0;
}

struct CaptureApi {
#ifdef Q_OS_WIN32
    std::function<BOOL(HWND, DWORD)> set = SetWindowDisplayAffinity;
    std::function<BOOL(HWND, DWORD*)> get = GetWindowDisplayAffinity;
    std::function<DWORD()> error = GetLastError;
#endif
};
class PenWindow : public QWindow {
    QBackingStore m_Backing{this};
    const Document& m_Document;
public:
    quint32 captureError = 0;
    bool hostCaptured = false;
    PenWindow(const Document& document, QScreen* screen) : m_Document(document) {
        setSurfaceType(QSurface::RasterSurface);
        QSurfaceFormat format; format.setAlphaBufferSize(8); setFormat(format);
        setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint |
                 Qt::WindowTransparentForInput | Qt::WindowDoesNotAcceptFocus);
        setScreen(screen); resize(1, 1);
        create();
    }
    bool excludeCapture(const CaptureApi& api = {}) {
#ifdef Q_OS_WIN32
        hostCaptured = false;
        const auto hwnd = reinterpret_cast<HWND>(winId());
        DWORD owner = 0;
        if (!IsWindow(hwnd)) { captureError = ERROR_INVALID_WINDOW_HANDLE; return false; }
        GetWindowThreadProcessId(hwnd, &owner);
        if (owner != GetCurrentProcessId() || GetAncestor(hwnd, GA_ROOT) != hwnd) { captureError = ERROR_ACCESS_DENIED; return false; }
        DWORD affinity = 0;
        SetLastError(0);
        const bool applied = api.set(hwnd, 0x11) != FALSE;
        captureError = applied ? 0 : api.error();
        if (applied && api.get(hwnd, &affinity) && affinity == 0x11) return true;
        if (!captureError) captureError = ERROR_NOT_SUPPORTED;
        // WDA_EXCLUDEFROMCAPTURE is not supported by every Windows/graphics
        // configuration. WDA_MONITOR is unsuitable for this full-screen pen
        // window: it could black out the streamed desktop. Reset to ordinary
        // capture and tell the client to use the pen already in the video.
        const bool reset = api.set(hwnd, 0) != FALSE;
        if (!reset && api.error()) captureError = api.error();
        affinity = 0;
        const bool verified = api.get(hwnd, &affinity) != FALSE;
        if ((verified && affinity != 0) || (!reset && !verified && applied)) return false;
        hostCaptured = true;
        return true;
#else
        return false;
#endif
    }
    void refresh() {
        if (m_Document.empty()) { hide(); return; }
        setGeometry(screen()->geometry()); show(); requestUpdate();
    }
    bool event(QEvent* event) override {
        if (event->type() == QEvent::UpdateRequest) { render(); return true; }
        return QWindow::event(event);
    }
    void exposeEvent(QExposeEvent*) override { if (isExposed()) render(); }
    void render() {
        if (!isExposed()) return;
        m_Backing.resize(size());
        const QRect rect(QPoint(0, 0), size());
        m_Backing.beginPaint(rect);
        QPainter painter(m_Backing.paintDevice());
        painter.setCompositionMode(QPainter::CompositionMode_Source);
        painter.fillRect(rect, Qt::transparent);
        painter.setCompositionMode(QPainter::CompositionMode_SourceOver);
        m_Document.paint(painter, rect);
        painter.end(); m_Backing.endPaint(); m_Backing.flush(rect);
    }
};

struct Peer {
    QPointer<QSslSocket> socket;
    QPointer<QSslSocket> transfer, clipboard;
    QString session;
    QString clientSession;
    QString host;
    QByteArray buffer;
    qint64 nextInput = 1, nextOutput = 1, lastSeen = 0;
    int messages = 0;
    qint64 bucket = 0;
    bool ready = false;
    bool hostAudio = false;
    bool followsDisplay = false;
    bool virtualPrivacy = false;
};
class Server : public QTcpServer {
public:
    Document document;
    QString statePath;
    QSslConfiguration ssl;
    PenWindow* window = nullptr;
    QVector<std::shared_ptr<Peer>> peers;
    bool hostCaptured = false;
    bool privacyAllowed = false;
    bool annotationAvailable = true;
    bool displayPreflightEnabled = false;
    bool virtualActive = false;
    std::function<void(QSslSocket*, bool)> share;
    bool allowClipboard = false, allowFiles = false;
    const Peer* singleController() const {
        if (privacyUntil <= clock.elapsed()) return nullptr;
        const Peer* controller = nullptr;
        for (const auto& peer : peers) {
            if (!peer->ready) continue;
            if (controller) return nullptr;
            controller = peer.get();
        }
        return controller;
    }
    bool hostAudioRequested() const {
        const auto peer = singleController();
        return peer && peer->hostAudio;
    }
    bool sharingActive() const { return share && singleController(); }
    bool clipboardAvailable() const { return allowClipboard && sharingActive(); }
    bool filesAvailable() const { return allowFiles && sharingActive(); }
    void setSharing(bool clipboard, bool files) {
        allowClipboard = clipboard;
        allowFiles = files;
        for (const auto& peer : peers) {
            if (!clipboardAvailable() && peer->clipboard) peer->clipboard->abort();
            if (!filesAvailable() && peer->transfer) peer->transfer->abort();
        }
    }
    QJsonObject capabilities() const {
        return {{"sharingV2", bool(share)}, {"files", filesAvailable()}, {"clipboard", clipboardAvailable()}};
    }
    std::weak_ptr<Peer> displayPeer;
    qint64 displayDeadline = 0;
    qint64 waitForDisconnectUntil = 0;
    PrivacyScreen privacy;
    std::weak_ptr<Peer> privacyOwner;
    std::weak_ptr<Peer> wakePeer;
    QString recentWake;
    qint64 refreshUntil = 0;
    QString privacyMode = "disabled";
    int privacyWallpaper = 1;
    bool privacyLocallyReleased = false;
    qint64 privacyUntil = 0;
    QString privacyDisplayId;
    bool turningOff = false;
    bool refreshing = false;
    qint64 nextRefresh = 0;
    qint64 privacyDisplayDeadline = 0;
    QElapsedTimer clock;
    QTimer heartbeat;

    Server() {
        setProxy(QNetworkProxy::NoProxy); clock.start();
        QObject::connect(&heartbeat, &QTimer::timeout, this, [this] {
            const auto state = readState(statePath);
            const auto current = peers;
            for (const auto& peer : current) {
                const bool waitingForDisplay = displayPeer.lock() == peer && displayDeadline > clock.elapsed();
                if (peer->clipboard && !clipboardAvailable()) peer->clipboard->abort();
                if (peer->transfer && !filesAvailable()) peer->transfer->abort();
                if (!peer->socket || (!waitingForDisplay && clock.elapsed() - peer->lastSeen > 10000) ||
                    (peer->ready && (!trustedCertificate(peer->socket->peerCertificate(), state) || peer->host != hostId(state)))) {
                    if (peer->socket) peer->socket->abort();
                }
            }
        });
        heartbeat.start(1000);
        auto timer = new QTimer(this);
        QObject::connect(timer, &QTimer::timeout, this, [this] {
            if (privacyUntil && clock.elapsed() >= privacyUntil) {
                renewPrivacy(false);
                return;
            }
            if (!privacyDisplayId.isEmpty() && clock.elapsed() >= privacyDisplayDeadline) {
                if (refreshing) { finishRefresh(false); return; }
                clearPrivacy(turningOff ? "virtualFailed" : "physicalPending");
                return;
            }
            if (const auto reason = privacy.check(); !reason.isEmpty()) {
                if (reason == "localRelease") privacyLocallyReleased = true;
                clearPrivacy(reason);
            }
        });
        timer->start(250);
    }
    ~Server() override {
        // QObject destroys child sockets after our document/peer members.
        // Their disconnected callbacks must not access destroyed members.
        heartbeat.stop(); close();
        const auto current = peers;
        for (const auto& peer : current) if (peer->socket) {
            stopSharing(peer);
            QObject::disconnect(peer->socket, nullptr, nullptr, nullptr);
            peer->socket->abort();
        }
        peers.clear();
    }
    void write(const std::shared_ptr<Peer>& peer, QJsonObject message, bool hello = false) {
        if (!peer->socket || peer->socket->state() != QAbstractSocket::ConnectedState) return;
        if (peer->socket->bytesToWrite() > 2 * 1024 * 1024) { peer->socket->abort(); return; }
        message["version"] = 1;
        message["seq"] = double(hello ? 0 : peer->nextOutput++);
        peer->socket->write(QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n');
    }
    void broadcast(const QJsonObject& message) {
        const auto current = peers;
        for (const auto& peer : current) if (peer->ready) write(peer, message);
        if (window) window->refresh();
    }
    void privacyStatus(const std::shared_ptr<Peer>& peer, const QString& error = {}) {
        const bool own = privacyOwner.lock() == peer;
        write(peer, {{"op", "privacyStatus"}, {"mode", own ? privacyMode : QString("disabled")},
            {"wallpaper", privacyWallpaper}, {"error", error},
            {"refreshPhysical", error.isEmpty() && wakePeer.lock() == peer && clock.elapsed() < refreshUntil}});
    }
    void clearPrivacy(QString error = {}, bool woke = false) {
        const auto owner = privacyOwner.lock();
        wakePeer.reset();
        recentWake.clear();
        if (woke && owner) {
            wakePeer = owner;
            recentWake = privacyDisplayId;
            refreshUntil = clock.elapsed() + 15000;
        }
        privacyOwner.reset();
        privacyDisplayId.clear();
        refreshing = false;
        privacyMode = "disabled";
        if (!privacy.stop()) error = "restore";
        if (owner) privacyStatus(owner, error);
    }
    QJsonObject privacyDisplayRequest() const {
        if (privacyDisplayId.isEmpty() || privacyOwner.expired() || privacyUntil <= clock.elapsed() ||
            privacyDisplayDeadline <= clock.elapsed()) return {};
        QJsonObject result{{"id", privacyDisplayId}, {"turnOff", turningOff}, {"refresh", refreshing}};
        if (refreshing && !turningOff) result["afterWake"] = recentWake;
        return result;
    }
    void finishRefresh(bool success, bool encoderFailed = false) {
        if (!turningOff) {
            clearPrivacy(success ? QString() : QStringLiteral("refreshFailed"));
            return;
        }
        // A failed video refresh is not permission to reveal the desktop.
        // The existing lease still enforces topology, release and timeout.
        refreshing = false;
        privacyDisplayId.clear();
        if (const auto owner = privacyOwner.lock())
            privacyStatus(owner, success ? QString() :
                (encoderFailed ? QStringLiteral("encoderStalled") : QStringLiteral("refreshFailed")));
    }
    void requestPrivacyDisplay(const std::shared_ptr<Peer>& peer, bool off, int wallpaper) {
        if (off && privacyMode == "off") { privacyStatus(peer); return; }
        if (off) {
            const auto reason = privacy.apply("virtual", wallpaper);
            if (!reason.isEmpty()) {
                if (reason == "localRelease") privacyLocallyReleased = true;
                privacy.stop();
                privacyOwner.reset();
                privacyMode = "disabled";
                privacyStatus(peer, reason);
                return;
            }
        } else {
            // Restoring a monitor must never keep the local input lock alive.
            privacy.stop();
        }
        privacyMode = "disabled";
        privacyOwner = peer;
        privacyWallpaper = wallpaper;
        turningOff = off;
        privacyDisplayId = QUuid::createUuid().toString(QUuid::WithoutBraces);
        privacyDisplayDeadline = clock.elapsed() + 40000;
    }
    void finishPrivacyDisplay(const QJsonObject& payload) {
        const auto owner = privacyOwner.lock();
        if (!owner || privacyDisplayRequest().isEmpty() || payload["id"].toString() != privacyDisplayId) return;
        const bool success = payload["success"].toBool();
        const bool encoderFailed = !success && payload["encoderFailed"].toBool();
        if (refreshing) {
            if (const auto reason = privacy.check(); !reason.isEmpty()) {
                if (reason == "localRelease") privacyLocallyReleased = true;
                clearPrivacy(reason);
            } else finishRefresh(success, encoderFailed);
            return;
        }
        if (!turningOff) {
            if (success) virtualActive = false;
            clearPrivacy(success ? QString() : QStringLiteral("physicalPending"), success);
            return;
        }
        if (const auto reason = privacy.check(); !reason.isEmpty()) {
            if (reason == "localRelease") privacyLocallyReleased = true;
            clearPrivacy(reason);
            return;
        }
        if (!success || !privacy.confirmVirtual(payload["output"].toString(), payload["monitor"].toString())) {
            clearPrivacy(encoderFailed ? QStringLiteral("encoderFailed") : QStringLiteral("virtualFailed"));
            return;
        }
        privacyDisplayId.clear();
        virtualActive = true;
        privacyMode = "off";
        privacyStatus(owner);
    }
    void renewPrivacy(bool active) {
        if (active && privacyAllowed) {
            privacyUntil = clock.elapsed() + 5000;
        } else if (privacyUntil) {
            privacyUntil = 0;
            for (const auto& peer : peers) stopSharing(peer);
            privacyLocallyReleased = false;
            clearPrivacy("inactive");
        }
    }
    void stopSharing(const std::shared_ptr<Peer>& peer) {
        if (peer->clipboard) peer->clipboard->abort();
        if (auto socket = peer->transfer.data()) {
            peer->transfer.clear();
            socket->abort();
        }
    }
    void disconnectPeer(const std::shared_ptr<Peer>& peer) {
        stopSharing(peer);
        if (displayPeer.lock() == peer) displayPeer.reset();
        if (wakePeer.lock() == peer) wakePeer.reset();
        if (privacyOwner.lock() == peer) clearPrivacy();
        peers.removeAll(peer);
        if (peer->ready) {
            document.removeOwner(peer->session);
            broadcast({{"op", "clear"}, {"owner", peer->session}});
        }
    }
    void replay(const std::shared_ptr<Peer>& peer) {
        // Each line stays bounded even when a complete document is large.
        for (const auto& value : document.snapshot()) {
            const auto stroke = value.toObject();
            const auto points = stroke["points"].toArray();
            write(peer, {{"op", "begin"}, {"owner", stroke["owner"]}, {"id", stroke["id"]}, {"color", stroke["color"]}, {"width", stroke["width"]}, {"point", points[0]}});
            for (int start = 1; start < points.size(); start += 64) {
                QJsonArray chunk;
                for (int i = start; i < qMin(start + 64, int(points.size())); ++i) chunk.append(points[i]);
                write(peer, {{"op", "points"}, {"owner", stroke["owner"]}, {"id", stroke["id"]}, {"points", chunk}});
            }
            if (stroke["ended"].toBool()) write(peer, {{"op", "end"}, {"owner", stroke["owner"]}, {"id", stroke["id"]}});
        }
    }
    void receive(const std::shared_ptr<Peer>& peer, const QJsonObject& message) {
        const auto state = readState(statePath);
        if (message["version"] != QJsonValue(1) || !trustedCertificate(peer->socket->peerCertificate(), state) || (peer->ready && peer->host != hostId(state))) { peer->socket->abort(); return; }
        peer->lastSeen = clock.elapsed();
        if (!peer->ready) {
            const auto session = message["session"].toString();
            const bool transfer = message["op"] == QJsonValue("share");
            if ((!transfer && message["op"] != QJsonValue("hello")) || message["seq"] != QJsonValue(0) ||
                !validId(session)) { peer->socket->abort(); return; }
            if (message["host"].toString().compare(hostId(state), Qt::CaseInsensitive) != 0) {
                channelEvent("HOST");
                peer->socket->abort(); return;
            }
            if (transfer) {
                auto socket = peer->socket.data();
                const bool clipboard = message["channel"] == QJsonValue("clipboard");
                if ((!clipboard && message["channel"] != QJsonValue("files")) ||
                    !(clipboard ? clipboardAvailable() : filesAvailable()) || !peer->buffer.isEmpty()) {
                    socket->abort(); return;
                }
                std::shared_ptr<Peer> parent;
                for (const auto& other : peers) {
                    if ((clipboard ? other->clipboard : other->transfer) ||
                        (other->ready && other->clientSession != session)) { socket->abort(); return; }
                    if (other->ready && other->clientSession == session && other->socket &&
                        other->socket->peerAddress() == socket->peerAddress() &&
                        other->socket->peerCertificate().toDer() == socket->peerCertificate().toDer()) parent = other;
                }
                if (!parent) { socket->abort(); return; }
                // Hand off only this socket. The authenticated parent retains
                // the lease, revocation checks, and its original document.
                QObject::disconnect(socket, nullptr, socket, nullptr);
                peers.removeAll(peer);
                peer->socket.clear();
                (clipboard ? parent->clipboard : parent->transfer) = socket;
                QObject::connect(socket, &QSslSocket::disconnected, this, [parent, socket] {
                    if (parent->clipboard == socket) parent->clipboard.clear();
                    if (parent->transfer == socket) parent->transfer.clear();
                    socket->deleteLater();
                });
                share(socket, clipboard);
                return;
            }
            // One document owner per certificate; replacement clears the prior
            // owner's strokes and cannot inherit its network session.
            const auto current = peers;
            for (const auto& other : current) {
                if (other != peer && other->ready && other->socket &&
                    other->socket->peerCertificate().toDer() == peer->socket->peerCertificate().toDer()) other->socket->abort();
            }
            // Document ownership is generated by the server. An authenticated
            // client cannot choose another peer's owner ID to clear its notes.
            peer->session = QUuid::createUuid().toString(QUuid::WithoutBraces);
            peer->clientSession = session; peer->host = hostId(state); peer->ready = true;
            peer->hostAudio = message["hostAudio"] == QJsonValue(true);
            peer->followsDisplay = message["dynamicOutput"].toBool();
            peer->virtualPrivacy = displayPreflightEnabled && peer->followsDisplay && message["virtualPrivacy"].toBool();
            if (!sharingActive()) for (const auto& other : peers) stopSharing(other);
            channelEvent("READY");
            write(peer, {{"op", "ready"}, {"host", hostId(state)}, {"session", session}, {"owner", peer->session},
                {"renderMode", hostCaptured ? "captured" : "local"}, {"annotationAvailable", annotationAvailable},
                {"sharingPolicy", capabilities()}, {"privacyScreen", privacyAllowed}, {"displayPreflight", displayPreflightEnabled},
                {"virtualPrivacy", peer->virtualPrivacy}, {"virtualActive", peer->virtualPrivacy && virtualActive},
                {"refreshAvailable", peer->virtualPrivacy}}, true);
            replay(peer); return;
        }
        if (!message["seq"].isDouble() || message["seq"].toDouble() != double(peer->nextInput++)) { peer->socket->abort(); return; }
        const auto bucket = clock.elapsed() / 1000;
        if (peer->bucket != bucket) { peer->bucket = bucket; peer->messages = 0; }
        if (++peer->messages > 160) { peer->socket->abort(); return; }
        const auto op = message["op"].toString();
        if (op == "ping") { write(peer, {{"op", "pong"}, {"sharingPolicy", capabilities()},
            {"virtualActive", peer->virtualPrivacy && virtualActive}}); return; }
        if (op == "endSharing") { stopSharing(peer); return; }
        if (op == "prepareDisplay" && displayPreflightEnabled) {
            if (!displayPeer.expired() && displayDeadline > clock.elapsed()) {
                write(peer, {{"op", "displayPrepared"}});
            } else {
                displayPeer = peer;
                displayDeadline = clock.elapsed() + 25000;
                // A live serverinfo endpoint doesn't mean the old encoder is free.
                waitForDisconnectUntil = message["recovering"].toBool() ? clock.elapsed() + 11000 : 0;
            }
            return;
        }
        if (op == "privacyScreen") {
            const auto mode = message["mode"].toString();
            const auto wallpaper = message["wallpaper"].toInt();
            if (!privacyAllowed) { privacyStatus(peer, "disabled"); return; }
            if (privacyUntil <= clock.elapsed() && mode != "disabled") { channelEvent("INACTIVE"); privacyStatus(peer, "inactive"); return; }
            if (const auto owner = privacyOwner.lock(); owner && owner != peer) {
                privacyStatus(peer, "busy"); return;
            }
            if ((mode != "wallpaper" && mode != "off" && mode != "disabled" &&
                 !((mode == "wake" || mode == "refresh" || mode == "refreshPhysical") && peer->virtualPrivacy)) ||
                wallpaper < 1 || wallpaper > 13 || message["wallpaper"].toDouble() != wallpaper) {
                privacyStatus(peer, "invalid"); return;
            }
            if (privacyLocallyReleased && mode != "disabled" && mode != "wake") {
                privacyStatus(peer, "localRelease"); return;
            }
            if (!privacyDisplayId.isEmpty()) {
                if (mode == "disabled") clearPrivacy();
                else privacyStatus(peer, "busy");
                return;
            }
            if (mode == "refreshPhysical") {
                if (wakePeer.lock() != peer || clock.elapsed() >= refreshUntil || virtualActive ||
                    privacyMode != "disabled" || !privacyOwner.expired() || recentWake.isEmpty()) {
                    privacyStatus(peer, "refreshFailed");
                    return;
                }
                wakePeer.reset();
                privacyOwner = peer;
                refreshing = true;
                turningOff = false;
                privacyDisplayId = QUuid::createUuid().toString(QUuid::WithoutBraces);
                privacyDisplayDeadline = clock.elapsed() + 10000;
                return;
            }
            wakePeer.reset();
            if (peer->virtualPrivacy) {
                if (mode == "refresh") {
                    if (privacyOwner.lock() != peer || privacyMode != "off" || !virtualActive ||
                        clock.elapsed() < nextRefresh) {
                        privacyStatus(peer, "refreshFailed");
                        return;
                    }
                    refreshing = true;
                    turningOff = true;
                    privacyDisplayId = QUuid::createUuid().toString(QUuid::WithoutBraces);
                    nextRefresh = clock.elapsed() + 3000;
                    privacyDisplayDeadline = clock.elapsed() + 16000;
                    return;
                }
                if (mode == "wallpaper" && privacyMode == "off") { privacyStatus(peer, "wakeFirst"); return; }
                if (mode == "wake" && privacyMode == "wallpaper") { privacyStatus(peer, "busy"); return; }
                if (mode == "off" || mode == "wake" || (mode == "disabled" && privacyMode == "off")) {
                    requestPrivacyDisplay(peer, mode == "off", wallpaper);
                    return;
                }
            }
            const auto error = privacy.apply(mode, wallpaper);
            privacyOwner.reset();
            privacyMode = "disabled";
            if (error.isEmpty() && mode != "disabled") {
                privacyOwner = peer;
                privacyMode = mode;
                privacyWallpaper = wallpaper;
            }
            privacyStatus(peer, error);
            return;
        }
        if (!document.apply(peer->session, message)) {
            write(peer, {{"op", "error"}, {"message", QStringLiteral("标注被拒绝或已达上限，请清空标注后重试。")}});
            return;
        }
        QJsonObject accepted = message; accepted.remove("seq"); accepted["owner"] = peer->session;
        broadcast(accepted);
    }
    bool displayPending() const {
        const auto now = clock.elapsed();
        return !displayPeer.expired() && displayDeadline > now &&
            (privacyUntil <= now || now >= waitForDisconnectUntil);
    }
    void displayPrepared() {
        if (displayPending()) {
            if (const auto peer = displayPeer.lock()) write(peer, {{"op", "displayPrepared"}});
        }
        displayPeer.reset();
    }
protected:
    void incomingConnection(qintptr descriptor) override {
        auto socket = new QSslSocket(this);
        if (!socket->setSocketDescriptor(descriptor)) { socket->deleteLater(); return; }
        if (peers.size() >= 4) { channelEvent("FULL"); socket->abort(); socket->deleteLater(); return; }
        channelEvent("TCP");
        auto peer = std::make_shared<Peer>(); peer->socket = socket; peer->lastSeen = clock.elapsed(); peers.append(peer);
        socket->setProxy(QNetworkProxy::NoProxy);
        socket->setSslConfiguration(ssl); socket->setReadBufferSize(MaxMessageBytes + 1);
        QObject::connect(socket, &QSslSocket::encrypted, socket, [this, peer, socket] {
            // The TLS key exchange establishes proof of possession. Sunshine's
            // enabled DER pairing list, rather than public CAs, authorizes it.
            channelEvent("TLS");
            const auto state = readState(statePath);
            if (!trustedCertificate(socket->peerCertificate(), state)) {
                channelEvent(!validId(hostId(state)) ? "STATE" : socket->peerCertificate().isNull() ? "NO_CERT" : "PAIRING");
                write(peer, {{"op", "rejected"}, {"reason", "pairingRequired"}}, true);
                socket->disconnectFromHost();
            }
        });
        QObject::connect(socket, &QSslSocket::readyRead, socket, [this, peer] {
            if (!peer->socket->isEncrypted()) { peer->socket->abort(); return; }
            while (peer->socket && peer->socket->bytesAvailable()) {
                peer->buffer += peer->socket->read(MaxMessageBytes + 1 - peer->buffer.size());
                int newline;
                while ((newline = peer->buffer.indexOf('\n')) >= 0) {
                    QJsonParseError error;
                    const auto parsed = QJsonDocument::fromJson(peer->buffer.left(newline), &error);
                    peer->buffer.remove(0, newline + 1);
                    if (error.error != QJsonParseError::NoError || !parsed.isObject()) { peer->socket->abort(); return; }
                    receive(peer, parsed.object());
                    if (!peer->socket || peer->socket->state() != QAbstractSocket::ConnectedState) return;
                }
                if (peer->buffer.size() > MaxMessageBytes) { peer->socket->abort(); return; }
            }
        });
        QObject::connect(socket, &QSslSocket::errorOccurred, socket, [](QAbstractSocket::SocketError error) {
            if (error == QAbstractSocket::SslHandshakeFailedError) channelEvent("TLS_FAILED");
        });
        QObject::connect(socket, &QSslSocket::disconnected, socket, [this, peer, socket] {
            channelEvent("CLOSED");
            disconnectPeer(peer); socket->deleteLater();
        });
        socket->startServerEncryption();
    }
};
}

QScreen* hostScreen(const QString& output) {
    if(output.isEmpty())return QGuiApplication::primaryScreen();
    const auto canonical=[](QString name) {
        name=name.trimmed().toUpper();
        if(name.startsWith(QStringLiteral("\\\\.\\")))name.remove(0,4);
        return name;
    };
    const auto expected=canonical(output);
    QScreen* selected=nullptr;
    for(auto candidate:QGuiApplication::screens()) {
        bool matches=canonical(candidate->name())==expected;
#ifdef Q_OS_WIN32
        // Qt's label can differ from the GDI name. The native monitor handle
        // identifies the exact screen without guessing from size or position.
        if(auto native=candidate->nativeInterface<QNativeInterface::QWindowsScreen>()) {
            MONITORINFOEXW info{};info.cbSize=sizeof(info);
            if(GetMonitorInfoW(native->handle(),reinterpret_cast<MONITORINFO*>(&info)))matches=canonical(QString::fromWCharArray(info.szDevice))==expected;
        }
#endif
        if(matches){if(selected)return nullptr;selected=candidate;}
    }
    return selected;
}

int runHost() {
    QGuiApplication::setQuitOnLastWindowClosed(false);
    const auto fail = [](const char* code) { fprintf(stdout, "LLREMOTE_ANNOTATION_ERROR_%s\n", code); fflush(stdout); return 2; };
    const QString statePath = qEnvironmentVariable("LLREMOTE_ANNOTATION_STATE");
    const QSslCertificate certificate(readPem(qEnvironmentVariable("LLREMOTE_ANNOTATION_CERT")), QSsl::Pem);
    const auto pemKey = readPem(qEnvironmentVariable("LLREMOTE_ANNOTATION_KEY"));
    QSslKey key(pemKey, QSsl::Rsa, QSsl::Pem, QSsl::PrivateKey);
    if (key.isNull()) key = QSslKey(pemKey, QSsl::Ec, QSsl::Pem, QSsl::PrivateKey);
    const QHostAddress address(qEnvironmentVariable("LLREMOTE_ANNOTATION_BIND"));
    bool validPort = false;
    const int port = qEnvironmentVariable("LLREMOTE_ANNOTATION_PORT").toInt(&validPort);
    if (certificate.isNull() || key.isNull() || !QSslSocket::supportsSsl()) return fail("TLS");
    if (address.isNull() || address.isMulticast() || address == QHostAddress::Any || address == QHostAddress::AnyIPv6 || !validPort || port <= 0 || port > 65535) return fail("BIND");
    auto output = qEnvironmentVariable("LLREMOTE_ANNOTATION_OUTPUT");
    Server server; server.statePath = statePath;
    server.share = LLSharing::accept;
    server.privacyAllowed = true;
    server.displayPreflightEnabled = qEnvironmentVariable("LLREMOTE_DISPLAY_PREFLIGHT") == "1";
    std::unique_ptr<PenWindow> window;
    QPointer<QScreen> penScreen;
    server.annotationAvailable = false;
    const auto updateScreen = [&](QScreen* screen) {
        if (penScreen.data() == screen && (!window || screen)) return;
        server.window = nullptr;
        window.reset();
        penScreen = screen;
        if (screen) {
            window = std::make_unique<PenWindow>(server.document, screen);
            if (!window->excludeCapture()) {
                fprintf(stdout, "LLREMOTE_ANNOTATION_PEN_UNAVAILABLE:%lu\n", static_cast<unsigned long>(window->captureError));
                window.reset();
            } else if (window->hostCaptured) {
                fprintf(stdout, "LLREMOTE_ANNOTATION_CAPTURE_FALLBACK:%lu\n", static_cast<unsigned long>(window->captureError));
            }
            fflush(stdout);
        }
        server.window = window.get();
        server.annotationAvailable = bool(window);
        server.hostCaptured = window && window->hostCaptured;
        const auto peers = server.peers;
        for (const auto& peer : peers) {
            if (!peer->ready || !peer->socket) continue;
            if (peer->followsDisplay) {
                server.write(peer, {{"op", "annotationDisplay"}, {"available", server.annotationAvailable},
                    {"renderMode", server.hostCaptured ? "captured" : "local"}});
            } else {
                peer->socket->abort();
            }
        }
        if (window) window->refresh();
    };
    updateScreen(hostScreen(output));
    QTimer screenTimer;
    QObject::connect(&screenTimer, &QTimer::timeout, &server, [&] { updateScreen(hostScreen(output)); });
    QObject::connect(qGuiApp, &QGuiApplication::screenRemoved, &server, [&](QScreen* removed) {
        if (penScreen == removed) updateScreen(nullptr);
    });
    screenTimer.start(500);
    server.ssl = QSslConfiguration::defaultConfiguration();
    server.ssl.setProtocol(QSsl::TlsV1_2OrLater);
    server.ssl.setLocalCertificate(certificate); server.ssl.setPrivateKey(key);
    server.ssl.setPeerVerifyMode(QSslSocket::QueryPeer);
    if (!server.listen(address, quint16(port))) return fail("BIND");

    const QByteArray pipe = qgetenv("LLREMOTE_PIPE_NAME"), token = qgetenv("LLREMOTE_SESSION_TOKEN");
    if (!pipe.startsWith("LLRemote-") || token.size() != 64) return fail("CONTROL");
    QLocalServer control; control.setSocketOptions(QLocalServer::UserAccessOption);
    if (!control.listen(QString::fromUtf8(pipe))) return fail("CONTROL");
    QObject::connect(&control, &QLocalServer::newConnection, &control, [&] {
        while (auto socket = control.nextPendingConnection()) {
            QObject::connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
            auto deadline = new QTimer(socket); deadline->setSingleShot(true);
            QObject::connect(deadline, &QTimer::timeout, socket, &QLocalSocket::abort); deadline->start(2000);
            QObject::connect(socket, &QLocalSocket::readyRead, socket, [&, socket] {
                auto buffer = socket->property("buffer").toByteArray() + socket->read(4097);
                if (buffer.size() > 4096) { socket->abort(); return; }
                if (!buffer.contains('\n')) { socket->setProperty("buffer", buffer); return; }
                const auto request = QJsonDocument::fromJson(buffer.left(buffer.indexOf('\n'))).object();
                const auto action = request["action"].toString();
                // Non-const QJsonObject::operator[] returns a reference to its object.
                const auto payload = request.value("payload").toObject();
                const QJsonValue active = payload.value("active");
                const QJsonValue newOutput = payload.value("output");
                const bool ok = request["version"] == QJsonValue(1) && tokenMatches(token, request["token"].toString().toUtf8()) &&
                    (action == "status" || action == "disconnect" || action == "displayPrepared" ||
                    (action == "privacyLease" && active.isBool()) ||
                    (action == "privacyDisplayResult" && payload["id"].isString() && payload["success"].isBool() &&
                     newOutput.isString() && newOutput.toString().size() <= 64) ||
                    (action == "annotationOutput" && newOutput.isString() && newOutput.toString().size() <= 256));
                if (ok && action == "privacyLease") {
                    if (payload["virtualActive"].isBool()) server.virtualActive = payload["virtualActive"].toBool();
                    server.setSharing(payload["clipboard"].toBool(), payload["files"].toBool());
                    server.renewPrivacy(active.toBool());
                }
                if (ok && action == "displayPrepared") server.displayPrepared();
                if (ok && action == "privacyDisplayResult") server.finishPrivacyDisplay(payload);
                if (ok && action == "annotationOutput") {
                    output = newOutput.toString();
                    updateScreen(hostScreen(output));
                }
                socket->write(QJsonDocument(QJsonObject{{"version", 1}, {"ok", ok}, {"connected", true},
                    {"displayPreflight", ok && server.displayPending()},
                    {"hostAudio", ok && action == "privacyLease" && server.hostAudioRequested()},
                    {"privacyDisplayRequest", ok ? server.privacyDisplayRequest() : QJsonObject()},
                    {"privacyActive", ok && (server.privacyMode != "disabled" || !server.privacyDisplayId.isEmpty())}}).toJson(QJsonDocument::Compact) + '\n');
                socket->disconnectFromServer();
                if (ok && action == "disconnect") QTimer::singleShot(30, QCoreApplication::instance(), &QCoreApplication::quit);
            });
        }
    });
#ifdef Q_OS_WIN32
    bool validParent = false;
    const auto parentPid = qEnvironmentVariable("LLREMOTE_ANNOTATION_PARENT").toUInt(&validParent);
    HANDLE parent = validParent ? OpenProcess(SYNCHRONIZE, FALSE, parentPid) : nullptr;
    if (!parent) return fail("PARENT");
    QTimer parentTimer;
    QObject::connect(&parentTimer, &QTimer::timeout, &parentTimer, [parent] { if (WaitForSingleObject(parent, 0) != WAIT_TIMEOUT) QCoreApplication::quit(); });
    parentTimer.start(500);
#endif
    fprintf(stdout, "LLREMOTE_ANNOTATION_READY\n"); fflush(stdout);
    const int result = QCoreApplication::exec();
    server.window = nullptr;
#ifdef Q_OS_WIN32
    CloseHandle(parent);
#endif
    return result;
}
}
