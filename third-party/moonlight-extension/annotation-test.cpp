#ifdef NDEBUG
#undef NDEBUG
#endif
#include <cassert>
#include <QCoreApplication>
#include <QTemporaryDir>
#include <QProcess>
#include <QDir>
#include <QImage>
#include <QFontDatabase>
#include <QThread>
#include <openssl/pem.h>
#include <openssl/x509.h>
#include <openssl/rsa.h>
#define SDL_MAIN_HANDLED
// Exercise the production TLS server without a desktop window or Sunshine.
#include "app/llremote/llsharing.cpp"
// Only the in-process test server uses this substitute. Never install input
// hooks or change an output on the developer desktop.
#include "app/llremote/llprivacyscreen.h"
namespace LLAnnotation {
struct FixturePrivacyScreen {
    bool guarding = false;
    QString reason;
    QString apply(const QString& mode, int) {
        guarding = mode == "virtual";
        return guarding || mode == "disabled" ? QString() : QStringLiteral("wallpaper");
    }
    bool confirmVirtual(const QString& name, const QString& monitor) {
        return guarding && name == QStringLiteral("\\\\.\\DISPLAY7") && monitor == QStringLiteral("DISPLAY\\LL_TEST\\1");
    }
    QString check() { return guarding ? reason : QString(); }
    bool stop() { guarding = false; reason.clear(); return true; }
};
}
#define PrivacyScreen FixturePrivacyScreen
#include "app/llremote/llannotationhost.cpp"
#undef PrivacyScreen
#include "app/llremote/llprivacyscreen.cpp"
// Also exercise the production client thread; identity/rendering boundaries use
// isolated fixtures and never load personal Moonlight settings or a desktop.
#include "app/llremote/llannotation.cpp"
#include "app/llremote/llremotebridge.cpp"
#include "app/llremote/llremoteshortcuts.h"
extern "C" bool LiGetEstimatedRttInfo(uint32_t*, uint32_t*) { return false; }
static QSslConfiguration fixtureClientSsl;
IdentityManager::IdentityManager() {}
IdentityManager* IdentityManager::get() { static IdentityManager identity; return &identity; }
QSslConfiguration IdentityManager::getSslConfig() { return fixtureClientSsl; }
Overlay::OverlayManager::OverlayManager() {}
Overlay::OverlayManager::~OverlayManager() {}
static QImage performanceFrame;
void Overlay::OverlayManager::setOverlayPixels(Overlay::OverlayType type, SDL_Surface* pixels) {
    if (type == Overlay::OverlayPerformance) {
        performanceFrame = pixels ? QImage(static_cast<uchar*>(pixels->pixels), pixels->w, pixels->h,
            pixels->pitch, QImage::Format_ARGB32).copy() : QImage();
    }
    if (pixels) SDL_FreeSurface(pixels);
}

struct Credentials {
    QByteArray certificate, key;
    QSslCertificate cert;
    QSslKey privateKey;
};
Credentials makeCredentials(const char* commonName = "NVIDIA GameStream Client") {
    auto key = EVP_RSA_gen(2048);
    auto certificate = X509_new();
    assert(key && certificate);
    X509_set_version(certificate, 2);
    ASN1_INTEGER_set(X509_get_serialNumber(certificate), 0);
    X509_gmtime_adj(X509_getm_notBefore(certificate), -60);
    X509_gmtime_adj(X509_getm_notAfter(certificate), 86400);
    X509_set_pubkey(certificate, key);
    auto name = X509_get_subject_name(certificate);
    X509_NAME_add_entry_by_txt(name, "CN", MBSTRING_ASC, reinterpret_cast<const unsigned char*>(commonName), -1, -1, 0);
    X509_set_issuer_name(certificate, name); assert(X509_sign(certificate, key, EVP_sha256()));
    auto certBio = BIO_new(BIO_s_mem()), keyBio = BIO_new(BIO_s_mem());
    PEM_write_bio_X509(certBio, certificate); PEM_write_bio_PrivateKey(keyBio, key, nullptr, nullptr, 0, nullptr, nullptr);
    char* data; const auto certSize = BIO_get_mem_data(certBio, &data); QByteArray cert(data, int(certSize));
    const auto keySize = BIO_get_mem_data(keyBio, &data); QByteArray pemKey(data, int(keySize));
    BIO_free(certBio); BIO_free(keyBio); X509_free(certificate); EVP_PKEY_free(key);
    return {cert, pemKey, QSslCertificate(cert), QSslKey(pemKey, QSsl::Rsa)};
}
bool waitFor(const std::function<bool()>& condition, int milliseconds = 5000) {
    QElapsedTimer timer; timer.start();
    while (!condition() && timer.elapsed() < milliseconds) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10); QThread::msleep(1);
    }
    return condition();
}
QString id() { return QUuid::createUuid().toString(QUuid::WithoutBraces); }

int main(int argc, char** argv) {
    QApplication app(argc, argv);
    assert(app.platformName() == "offscreen");
#ifdef Q_OS_WIN32
    // The Qt offscreen plugin doesn't enumerate installed Windows fonts.
    const auto fonts = qEnvironmentVariable("WINDIR") + "/Fonts/";
    QFontDatabase::addApplicationFont(fonts + "msyh.ttc");
    QFontDatabase::addApplicationFont(fonts + "msyhbd.ttc");
#endif
    app.setQuitOnLastWindowClosed(false);
    using namespace LLAnnotation;
#ifdef Q_OS_WIN32
    {
        POINTER_DEVICE_INFO devices[2]{};
        devices[0].pointerDeviceType = POINTER_DEVICE_TYPE_TOUCH;
        wcscpy_s(devices[0].productString, L"\\??\\VIRTUAL_DIGITIZER");
        const auto virtualName = [](HANDLE) { return QStringLiteral("\\\\?\\VIRTUAL_DIGITIZER"); };
        const auto flags = NID_READY | NID_INTEGRATED_TOUCH | NID_MULTI_INPUT;
        assert(classifyDigitizers(flags, devices, 1, virtualName).isEmpty());
        assert(classifyDigitizers(flags, devices, 1, [](HANDLE) { return QString(); }) == "digitizerRead");
        assert(classifyDigitizers(flags, devices, 1, [](HANDLE) { return QStringLiteral("\\\\?\\VIRTUAL_DIGITIZER_extra"); }) == "touchOther");
        assert(classifyDigitizers(flags, devices, 0, virtualName) == "digitizerUnknown");
        assert(classifyDigitizers(0, devices, 0, virtualName).isEmpty());
        devices[1].pointerDeviceType = POINTER_DEVICE_TYPE_TOUCH;
        assert(classifyDigitizers(flags, devices, 2, virtualName) == "digitizerMismatch");
        devices[1].device = reinterpret_cast<HANDLE>(1);
        const auto mixed = [&](HANDLE device) {
            return device ? QStringLiteral("\\\\?\\HID#test") : virtualName(device);
        };
        assert(classifyDigitizers(flags, devices, 2, mixed) == "touchHid");
        devices[1].pointerDeviceType = POINTER_DEVICE_TYPE_EXTERNAL_PEN;
        assert(classifyDigitizers(flags, devices, 2, mixed) == "penDevice");
        devices[1].pointerDeviceType = POINTER_DEVICE_TYPE_INTEGRATED_PEN;
        assert(classifyDigitizers(flags, devices, 2, mixed) == "penDevice");
        devices[1].pointerDeviceType = POINTER_DEVICE_TYPE_TOUCH_PAD;
        assert(classifyDigitizers(flags, devices, 2, mixed) == "touchPad");
        devices[1].pointerDeviceType = POINTER_DEVICE_TYPE_MAX;
        assert(classifyDigitizers(flags, devices, 2, mixed) == "digitizerUnknown");
        const auto synthetic = [](POINTER_DEVICE_TYPE type, const QString& id, const QString& rawId) {
            return windowsVirtualDigitizer(type, QStringLiteral("\\??\\Microsoft HID RID\\000D_") + id,
                QStringLiteral("\\\\?\\Microsoft HID RID\\000D_") + rawId);
        };
        assert(synthetic(POINTER_DEVICE_TYPE_TOUCH, "0004\\12", "0004\\12"));
        assert(synthetic(POINTER_DEVICE_TYPE_INTEGRATED_PEN, "0002\\6", "0002\\6"));
        assert(!synthetic(POINTER_DEVICE_TYPE_TOUCH, "0004\\12", "0004\\13"));
        assert(!synthetic(POINTER_DEVICE_TYPE_TOUCH, "0002\\6", "0002\\6"));
        assert(!synthetic(POINTER_DEVICE_TYPE_TOUCH_PAD, "0004\\12", "0004\\12"));
        assert(!synthetic(POINTER_DEVICE_TYPE_TOUCH, "0004\\1x", "0004\\1x"));
        assert(!synthetic(POINTER_DEVICE_TYPE_TOUCH, "0004\\", "0004\\"));
        assert(!synthetic(POINTER_DEVICE_TYPE_TOUCH, "0004\\3\\4", "0004\\3\\4"));
        wcscpy_s(devices[0].productString, L"\\??\\Microsoft HID RID\\000D_0004\\3");
        devices[1].pointerDeviceType = POINTER_DEVICE_TYPE_TOUCH;
        assert(classifyDigitizers(flags, devices, 2, [](HANDLE device) {
            return device ? QStringLiteral("\\\\?\\HID#test") :
                            QStringLiteral("\\\\?\\Microsoft HID RID\\000D_0004\\3");
        }) == "touchHid");
        assert(privacyMessage("touchHid") != privacyMessage("digitizerRead"));
        assert(displayInstance(QStringLiteral("\\\\?\\DISPLAY#ll_test#1#{fixture}")) == QStringLiteral("DISPLAY\\LL_TEST\\1"));
        assert(displayInstance(QStringLiteral("\\\\?\\ROOT#OTHER#1#{fixture}")).isEmpty());
        const auto result = digitizerError();
        fprintf(stdout, "Digitizer checks passed, local flags=%d, result=%s\n",
            GetSystemMetrics(SM_DIGITIZER), result.isEmpty() ? "allowed" : qPrintable(result));
        fflush(stdout);
    }
#endif
    const auto owner = id(), otherOwner = id(), stroke = id();
    Document document;
    const QJsonObject begin{{"op", "begin"}, {"id", stroke}, {"color", "#ff4d4f"}, {"width", 4}, {"point", QJsonArray{0.25, 0.5}}};
    assert(document.apply(owner, begin));
    assert(!document.apply(otherOwner, {{"op", "points"}, {"id", stroke}, {"points", QJsonArray{QJsonValue(QJsonArray{0.5, 0.5})}}}));
    assert(!document.apply(owner, {{"op", "points"}, {"id", stroke}, {"points", QJsonArray{QJsonValue(QJsonArray{2.0, 0.5})}}}));
    assert(document.pointCount() == 1);
    QJsonArray invalidChunk; invalidChunk.append(QJsonArray{0.5, 0.5}); invalidChunk.append(QJsonArray{-1.0, 0.5});
    assert(!document.apply(owner, {{"op", "points"}, {"id", stroke}, {"points", invalidChunk}})); assert(document.pointCount() == 1);
    assert(document.apply(otherOwner, {{"op", "clear"}})); assert(document.strokeCount() == 1);
    assert(document.apply(owner, {{"op", "points"}, {"id", stroke}, {"points", QJsonArray{QJsonValue(QJsonArray{0.75, 0.5})}}}));
    assert(document.apply(owner, {{"op", "end"}, {"id", stroke}}));
    assert(!document.apply(owner, {{"op", "points"}, {"id", stroke}, {"points", QJsonArray{QJsonValue(QJsonArray{0.9, 0.5})}}}));
    Document restored; assert(restored.restore(document.snapshot())); assert(restored.pointCount() == 2);
    QImage image(400, 200, QImage::Format_ARGB32); image.fill(Qt::transparent);
    { QPainter painter(&image); restored.paint(painter, {0, 0, 400, 200}); }
    assert(qAlpha(image.pixel(200, 100)) > 0); assert(qAlpha(image.pixel(200, 20)) == 0);
    assert(document.apply(owner, {{"op", "undo"}})); assert(document.empty());
    auto invalid = begin; invalid["color"] = "red<script>"; assert(!document.apply(owner, invalid));
    invalid = begin; invalid["width"] = 100; assert(!document.apply(owner, invalid));

    View view; QPointF before, after;
    assert(view.point({400, 300}, 800, 600, 16.0/9, before));
    assert(!view.point({400, 20}, 800, 600, 16.0/9, after));
    view.zoomAt(2, {400, 300}, 800, 600, 16.0/9);
    assert(view.point({400, 300}, 800, 600, 16.0/9, after)); assert(before == after);
    view.pan({10000, 10000}, 800, 600, 16.0/9);
    auto rect = view.rectangle(800, 600, 16.0/9); assert(rect.left() <= 0.01 && rect.top() <= 0.01);
    view.reset(); assert(view.zoom == 1 && view.panX == 0 && view.panY == 0);
    assert(view.point({300, 300}, 800, 600, 16.0/9, before));
    view.zoomAt(2, {300, 300}, 800, 600, 16.0/9);
    assert(view.point({300, 300}, 800, 600, 16.0/9, after)); assert((before - after).manhattanLength() < 0.00001);
    assert(view.point({600, 600}, 1600, 1200, 16.0/9, after)); assert((before - after).manhattanLength() < 0.00001);

    const auto serverKeys = makeCredentials("Sunshine Gamestream Host"), paired = makeCredentials(), foreign = makeCredentials();
    const auto host = id();
    QJsonArray pairedDevices{QJsonObject{{"cert", QString::fromUtf8(paired.certificate)}, {"enabled", "true"}}};
    QJsonObject state{{"root", QJsonObject{{"uniqueid", host}, {"named_devices", pairedDevices}}}};
    assert(trustedCertificate(paired.cert, state)); assert(!trustedCertificate(foreign.cert, state));
    auto disabled = state; auto root = disabled["root"].toObject(); auto devices = root["named_devices"].toArray(); auto device = devices[0].toObject(); device["enabled"] = "false"; devices[0] = device; root["named_devices"] = devices; disabled["root"] = root;
    assert(!trustedCertificate(paired.cert, disabled));
    const QJsonArray legacyDevices{QJsonObject{{"certs", QJsonArray{QString::fromUtf8(paired.certificate)}}}};
    const QJsonObject legacyState{{"root", QJsonObject{{"uniqueid", host}, {"devices", legacyDevices}}}};
    assert(trustedCertificate(paired.cert, legacyState));
    assert(!trustedCertificate(foreign.cert, legacyState));
    root["devices"] = legacyDevices; disabled["root"] = root;
    assert(!trustedCertificate(paired.cert, disabled));
    QTemporaryDir temporary(QDir::currentPath() + "/tls-fixture-XXXXXX"); assert(temporary.isValid());
    const auto statePath = temporary.filePath("sunshine_state.json");
    const auto save = [&](const QJsonObject& value) { QFile file(statePath); assert(file.open(QIODevice::WriteOnly)); file.write(QJsonDocument(value).toJson()); };
    save(legacyState);
    Server server; server.statePath = statePath;
    server.ssl = QSslConfiguration::defaultConfiguration(); server.ssl.setProtocol(QSsl::TlsV1_2OrLater);
    server.ssl.setLocalCertificate(serverKeys.cert); server.ssl.setPrivateKey(serverKeys.privateKey);
    server.ssl.setPeerVerifyMode(QSslSocket::QueryPeer);
    assert(server.listen(QHostAddress::LocalHost, 0));
    auto clientConfig = QSslConfiguration::defaultConfiguration(); clientConfig.setProtocol(QSsl::TlsV1_2OrLater);
    clientConfig.setLocalCertificate(paired.cert); clientConfig.setPrivateKey(paired.privateKey); clientConfig.setCaCertificates({serverKeys.cert});
    QSslSocket client; client.setSslConfiguration(clientConfig);
    QObject::connect(&client, qOverload<const QList<QSslError>&>(&QSslSocket::sslErrors), &client, [&](const QList<QSslError>& errors) { assert(client.peerCertificate().toDer() == serverKeys.cert.toDer()); client.ignoreSslErrors(errors); });
    QByteArray buffer; QJsonArray replies;
    QObject::connect(&client, &QSslSocket::readyRead, &client, [&] {
        buffer += client.readAll(); int newline;
        while ((newline = buffer.indexOf('\n')) >= 0) { replies.append(QJsonDocument::fromJson(buffer.left(newline)).object()); buffer.remove(0, newline + 1); }
    });
    client.connectToHostEncrypted("127.0.0.1", server.serverPort());
    assert(waitFor([&] { return client.isEncrypted(); }));
    const auto write = [&](QJsonObject packet, int sequence) { packet["version"] = 1; packet["seq"] = sequence; client.write(QJsonDocument(packet).toJson(QJsonDocument::Compact) + '\n'); };
    write({{"op", "hello"}, {"session", owner}, {"host", host}}, 0);
    assert(waitFor([&] { return !replies.isEmpty(); })); assert(replies[0].toObject()["op"] == QJsonValue("ready"));
    assert(replies[0].toObject()["renderMode"] == QJsonValue("local"));
    assert(!replies[0].toObject()["privacyScreen"].toBool());
    write(begin, 1); assert(waitFor([&] { return server.document.strokeCount() == 1 && replies.size() == 2; }));
    const auto assignedOwner = replies[0].toObject()["owner"].toString();
    assert(validId(assignedOwner) && assignedOwner != owner);
    assert(replies[1].toObject()["owner"] == QJsonValue(assignedOwner));
    Document receiver; assert(receiver.apply(assignedOwner, replies[1].toObject()));
    assert(receiver.snapshot() == server.document.snapshot());
    write({{"op", "privacyScreen"}, {"mode", "wallpaper"}, {"wallpaper", 1}}, 2);
    assert(waitFor([&] { return replies.size() == 3; }));
    assert(replies.last().toObject()["op"] == QJsonValue("privacyStatus"));
    assert(replies.last().toObject()["error"] == QJsonValue("disabled"));
    server.privacyAllowed = true;
    write({{"op", "privacyScreen"}, {"mode", "wallpaper"}, {"wallpaper", 1}}, 3);
    assert(waitFor([&] { return replies.size() == 4; }));
    assert(replies.last().toObject()["error"] == QJsonValue("inactive"));
    server.renewPrivacy(true);
    assert(!server.hostAudioRequested()); // A legacy hello defaults to muted.
    write({{"op", "privacyScreen"}, {"mode", "wallpaper"}, {"wallpaper", 14}}, 4);
    assert(waitFor([&] { return replies.size() == 5; }));
    assert(replies.last().toObject()["error"] == QJsonValue("invalid"));
    {
#include "sharing-test.cpp.inc"
    }
    server.renewPrivacy(false);
    server.privacyAllowed = false;

    QSslSocket outsider; auto outsiderConfig = clientConfig; outsiderConfig.setLocalCertificate(foreign.cert); outsiderConfig.setPrivateKey(foreign.privateKey); outsider.setSslConfiguration(outsiderConfig);
    QObject::connect(&outsider, qOverload<const QList<QSslError>&>(&QSslSocket::sslErrors), &outsider, [&](const QList<QSslError>& errors) { outsider.ignoreSslErrors(errors); });
    outsider.connectToHostEncrypted("127.0.0.1", server.serverPort());
    assert(waitFor([&] { return outsider.state() == QAbstractSocket::UnconnectedState; }));
    assert(server.document.strokeCount() == 1);
    // A newly paired second identity choosing the same client session cannot
    // steal the first connection's server-assigned document ownership.
    auto sharingState = state; auto sharingRoot = sharingState["root"].toObject(); auto sharingDevices = sharingRoot["named_devices"].toArray();
    sharingDevices.append(QJsonObject{{"cert", QString::fromUtf8(foreign.certificate)}, {"enabled", true}}); sharingRoot["named_devices"] = sharingDevices; sharingState["root"] = sharingRoot; save(sharingState);
    outsider.connectToHostEncrypted("127.0.0.1", server.serverPort()); assert(waitFor([&] { return outsider.isEncrypted(); }));
    outsider.write(QJsonDocument(QJsonObject{{"version", 1}, {"seq", 0}, {"op", "hello"}, {"session", owner}, {"host", host}}).toJson(QJsonDocument::Compact) + '\n');
    assert(waitFor([&] { return outsider.bytesAvailable() > 0; }));
    const auto outsiderHello = QJsonDocument::fromJson(outsider.readAll().split('\n')[0]).object();
    assert(outsiderHello["op"] == QJsonValue("ready") && outsiderHello["owner"].toString() != assignedOwner);
    outsider.write(QJsonDocument(QJsonObject{{"version", 1}, {"seq", 1}, {"op", "clear"}}).toJson(QJsonDocument::Compact) + '\n');
    assert(waitFor([&] { return replies.size() >= 6; }));
    assert(server.document.strokeCount() == 1 && client.state() == QAbstractSocket::ConnectedState);
    outsider.abort(); assert(waitFor([&] { return server.peers.size() == 1; }));
    // Revocation is enforced on the next request, as well as the heartbeat.
    save(disabled); write({{"op", "ping"}}, 5);
    assert(waitFor([&] { return client.state() == QAbstractSocket::UnconnectedState && server.document.empty(); }));
    save(state); replies = {}; buffer.clear(); server.hostCaptured = true;
    client.connectToHostEncrypted("127.0.0.1", server.serverPort()); assert(waitFor([&] { return client.isEncrypted(); }));
    write({{"op", "hello"}, {"session", owner}, {"host", id()}}, 0);
    assert(waitFor([&] { return client.state() == QAbstractSocket::UnconnectedState; })); assert(replies.isEmpty());
    client.connectToHostEncrypted("127.0.0.1", server.serverPort()); assert(waitFor([&] { return client.isEncrypted(); }));
    write({{"op", "hello"}, {"session", owner}, {"host", host}}, 0); assert(waitFor([&] { return !replies.isEmpty(); }));
    assert(replies[0].toObject()["renderMode"] == QJsonValue("captured"));
    write(begin, 1); assert(waitFor([&] { return server.document.strokeCount() == 1; }));
    write(begin, 1); // Replayed sequence must close the channel and clear its owner.
    assert(waitFor([&] { return client.state() == QAbstractSocket::UnconnectedState && server.document.empty(); }));
    // The streaming loop can pause the main Qt event loop. Both peers must
    // complete TLS and hello entirely in their independent event threads.
    fixtureClientSsl = clientConfig;
    std::atomic<int> fixturePort{0};
    std::atomic<int> fixtureStrokes{0};
    std::atomic<int> fixtureDisplayRequests{0};
    std::atomic<int> releaseTicks{0};
    std::atomic<int> privacyAction{0}, privacyRequests{0};
    std::atomic<int> refreshRequests{0}, physicalRefreshes{0};
    std::atomic<int> fixtureAnnotationOutput{0};
    std::atomic<bool> fixtureStop{false}, hostAudioRequested{false};
    auto serverThread = QThread::create([&] {
        Server isolated; isolated.statePath = statePath; isolated.ssl = server.ssl;
        isolated.privacyAllowed = true;
        isolated.displayPreflightEnabled = true;
        assert(isolated.listen(QHostAddress::LocalHost, 0));
        fixturePort.store(isolated.serverPort());
        QEventLoop loop; QTimer timer;
        QObject::connect(&timer, &QTimer::timeout, &timer, [&] {
            fixtureStrokes.store(isolated.document.strokeCount());
            if (privacyAction.load() > 0) isolated.renewPrivacy(true);
            if (privacyAction.load() == 4) isolated.privacy.reason = "localRelease";
            if (privacyAction.load() == 5) isolated.renewPrivacy(false);
            hostAudioRequested.store(isolated.hostAudioRequested());
            if (privacyAction.load() == 8) {
                isolated.renewPrivacy(true);
                if (!isolated.displayPeer.expired()) {
                    assert(!isolated.displayPending());
                    if (++releaseTicks == 20) {
                        privacyAction.store(0);
                        isolated.renewPrivacy(false);
                    }
                }
            }
            const auto request = isolated.privacyDisplayRequest();
            if (!request.isEmpty() && privacyAction.load() >= 2) {
                const bool off = request["turnOff"].toBool();
                const bool refresh = request["refresh"].toBool();
                if (refresh && !off) {
                    ++physicalRefreshes;
                    assert(!isolated.virtualActive && !request["afterWake"].toString().isEmpty());
                    assert(request["afterWake"] != request["id"]);
                }
                else if (refresh) { ++refreshRequests; assert(isolated.virtualActive); }
                else ++privacyRequests;
                assert(isolated.privacy.guarding == off);
                assert(isolated.privacyMode == (refresh && off ? "off" : "disabled"));
                QJsonObject result{{"id", "stale"}, {"success", privacyAction.load() == 2}, {"monitor", "DISPLAY\\LL_TEST\\1"},
                                   {"output", off ? QStringLiteral("\\\\.\\DISPLAY7") : QString()}};
                isolated.finishPrivacyDisplay(result);
                assert(isolated.privacyDisplayRequest() == request);
                result["id"] = request["id"];
                if (privacyAction.load() == 6) {
                    result["monitor"] = "DISPLAY\\OTHER\\1";
                    result["success"] = true;
                }
                if (privacyAction.load() == 7) result["encoderFailed"] = true;
                isolated.finishPrivacyDisplay(result);
                assert(isolated.privacyDisplayRequest().isEmpty());
                if (refresh && off) assert(isolated.privacyMode == "off" && isolated.privacy.guarding);
            }
            if (isolated.displayPending()) {
                ++fixtureDisplayRequests;
                isolated.displayPrepared();
            }
            if (const auto change = fixtureAnnotationOutput.exchange(0)) {
                auto peers = isolated.peers;
                for (const auto& peer : peers) {
                    if (peer->ready && peer->followsDisplay)
                        isolated.write(peer, {{"op", "annotationDisplay"}, {"available", change == 2}, {"renderMode", "local"}});
                }
            }
            if (fixtureStop.load()) loop.quit();
        });
        timer.start(10); loop.exec();
    });
    save(state); serverThread->start();
    QElapsedTimer fixtureClock; fixtureClock.start();
    while (!fixturePort.load() && fixtureClock.elapsed() < 5000) QThread::msleep(1);
    assert(fixturePort.load() > PortOffset);
    SDL_SetHint(SDL_HINT_VIDEODRIVER, "dummy");
    assert(SDL_Init(SDL_INIT_VIDEO | SDL_INIT_EVENTS) == 0);
    {
        LLRemoteShortcuts shortcuts;
        const auto ctrl = [](const char* key) {
            return QJsonObject{{"key", key}, {"ctrl", true}, {"alt", false}, {"shift", false}};
        };
        shortcuts.set({{"mouse", ctrl("Z")}, {"fullscreen", QJsonObject{{"key", "F11"}}},
                       {"hostMute", ctrl("H")}, {"volumeUp", ctrl("7")}, {"sharing", ctrl("F9")}});
        SDL_KeyboardEvent key{};
        QByteArray action;
        const auto press = [&](SDL_Keycode code, Uint16 mods = KMOD_CTRL) {
            key.state = SDL_PRESSED; key.repeat = 0;
            key.keysym.sym = code; key.keysym.scancode = SDL_GetScancodeFromKey(code); key.keysym.mod = mods;
            return shortcuts.consume(key, action);
        };
        assert(!press(SDLK_h, KMOD_SHIFT));
        assert(!press(SDLK_h, KMOD_CTRL | KMOD_GUI));
        assert(!press(SDLK_h, KMOD_CTRL | KMOD_MODE));
        assert(press(SDLK_h) && action == "hostMute");
        key.repeat = 1;
        assert(shortcuts.consume(key, action) && action.isEmpty());
        assert(press(SDLK_F11, KMOD_NONE) && action == "fullscreen");
        assert(press(SDLK_7) && action == "volumeUp");
        assert(press(SDLK_z) && action == "mouse");
        assert(press(SDLK_F9) && action == "sharing");
        shortcuts.set({{"viewing", ctrl("K")}});
        for (auto scan : {SDL_SCANCODE_F9, SDL_SCANCODE_H, SDL_SCANCODE_Z, SDL_SCANCODE_7, SDL_SCANCODE_F11}) {
            key.state = SDL_RELEASED; key.keysym.scancode = scan; key.keysym.mod = KMOD_NONE;
            assert(shortcuts.consume(key, action) && action.isEmpty());
            assert(!shortcuts.consume(key, action));
        }
        assert(!press(SDLK_h));
        assert(press(SDLK_k) && action == "viewing");
        fprintf(stdout, "SDL shortcuts: custom keys, modifiers, repeat suppression, rebinding and releases passed\n");
    }
    auto window = SDL_CreateWindow("isolated annotation fixture", 0, 0, 800, 600, SDL_WINDOW_HIDDEN);
    assert(window);
    const auto fixturePipe=QStringLiteral("LLRemote-annotation-test-")+id();
    const QByteArray fixtureToken(64,'a');
    qputenv("LLREMOTE_PIPE_NAME",fixturePipe.toUtf8()); qputenv("LLREMOTE_SESSION_TOKEN",fixtureToken);
    qputenv("LLREMOTE_VIEWING","1"); qunsetenv("LLREMOTE_ANNOTATION_HOST");
    LLRemoteBridge::start();
    const auto ipcStatus=[&](QJsonObject payload = {}) {
        QLocalSocket pipe;
        assert(waitFor([&] {
            if (pipe.state() == QLocalSocket::ConnectedState) return true;
            if (pipe.state() == QLocalSocket::UnconnectedState) pipe.connectToServer(fixturePipe);
            return pipe.waitForConnected(100);
        }));
        pipe.write(QJsonDocument(QJsonObject{{"version",1},{"token",QString::fromUtf8(fixtureToken)},{"action","status"},{"payload",payload}}).toJson(QJsonDocument::Compact)+'\n');
        pipe.flush(); assert(pipe.waitForReadyRead(5000));
        QByteArray response=pipe.readAll();
        while(!response.contains('\n')) { assert(pipe.waitForReadyRead(5000)); response+=pipe.readAll(); }
        const auto value=QJsonDocument::fromJson(response.split('\n')[0]).object();
        assert(value["ok"]==QJsonValue(true)); return value["annotation"].toObject();
    };
    {
        Overlay::OverlayManager renderer;
        const auto update = [&] {
            SDL_Event event{};
            do {
                assert(SDL_WaitEventTimeout(&event, 2000) == 1);
            } while (event.type != SDL_USEREVENT || event.user.code != LLRemoteBridge::PerformanceEvent);
            LLRemoteBridge::refreshPerformance(window, renderer);
        };
        const auto windows = QApplication::topLevelWindows();
        ipcStatus({{"performance", true}});
        update();
        assert(!performanceFrame.isNull() && performanceFrame.pixelColor(15, 15).alpha() > 0);
        assert(performanceFrame.pixelColor(performanceFrame.width()-1, performanceFrame.height()-1).alpha() == 0);
        const auto empty = performanceFrame;
        LLRemoteBridge::setConnected(true);
        VIDEO_STATS sample{};
        sample.renderedFps = 59.9f;
        LLRemoteBridge::publishMetrics(sample, 15.7);
        update();
        assert(performanceFrame != empty);
        renderer.setOverlayPixels(Overlay::OverlayAnnotation, nullptr);
        assert(!performanceFrame.isNull());
        assert(performanceFrame.save("performance-preview.png"));
        ipcStatus({{"performance", false}});
        update();
        assert(performanceFrame.isNull() && QApplication::topLevelWindows() == windows);
        LLRemoteBridge::setConnected(false);
    }
    // Discovery prefers an unreachable alternate route; the LL-selected route
    // must still authenticate and exchange strokes with the requested endpoint.
    NvComputer computer; computer.activeAddress = NvAddress("192.0.2.10", 47989);
    const auto endpoint=[&](int port) { qputenv("LLREMOTE_ANNOTATION_ENDPOINT",QJsonDocument(QJsonObject{{"address","127.0.0.1"},{"httpPort",port-PortOffset}}).toJson(QJsonDocument::Compact)); };
    endpoint(fixturePort.load());
    NvAddress selected;
    assert(annotationAddress(computer.activeAddress,selected));
    assert(selected.address()=="127.0.0.1" && selected.port()==fixturePort.load()-PortOffset);
    computer.uuid = host; computer.serverCert = serverKeys.cert;
    {
        // Close before ServerHello, then relay the second handshake unmodified.
        QTcpServer relay;
        QList<int> helloSizes;
        assert(relay.listen(QHostAddress::LocalHost, 0));
        QObject::connect(&relay, &QTcpServer::newConnection, &relay, [&] {
            auto incoming = relay.nextPendingConnection();
            auto upstream = new QTcpSocket(incoming);
            QObject::connect(incoming, &QTcpSocket::readyRead, incoming, [&, incoming, upstream] {
                if (!incoming->property("started").toBool()) {
                    if (incoming->bytesAvailable() < 5) return;
                    const auto header = incoming->peek(5);
                    const int size = 5 + quint8(header[3]) * 256 + quint8(header[4]);
                    if (incoming->bytesAvailable() < size) return;
                    incoming->setProperty("started", true);
                    helloSizes.append(size);
                    if (helloSizes.size() == 1) {
                        incoming->readAll();
                        incoming->disconnectFromHost();
                        return;
                    }
                    upstream->connectToHost(QHostAddress::LocalHost, fixturePort.load());
                }
                upstream->write(incoming->readAll());
            });
            QObject::connect(upstream, &QTcpSocket::readyRead, incoming, [incoming, upstream] {
                incoming->write(upstream->readAll());
            });
            QObject::connect(incoming, &QTcpSocket::disconnected, incoming, &QObject::deleteLater);
        });
        endpoint(relay.serverPort());
        LLRemoteInput::watching.store(false);
        startSession(&computer, window, 1920, 1080);
        assert(applyPrivacy({{"mode", "wallpaper"}, {"wallpaper", 3}}));
        const bool replied = waitFor([] { return !privacyStatus()["pending"].toBool(); });
        fprintf(stdout, "ClientHello sizes %d -> %d, reply %s\n", helloSizes.value(0), helloSizes.value(1),
            QJsonDocument(privacyStatus()).toJson(QJsonDocument::Compact).constData());
        fflush(stdout);
        assert(replied && helloSizes.size() == 2 && helloSizes[1] < helloSizes[0]);
        assert(privacyStatus()["available"].toBool());
        assert(privacyStatus()["error"] == QJsonValue(privacyMessage("inactive")));
        stopSession();
        endpoint(fixturePort.load());
    }
    if (argc == 2) {
        const QFileInfo executable(app.arguments().at(1));
        assert(executable.isFile());
        QTcpServer reservation;
        assert(reservation.listen(QHostAddress::LocalHost, 0));
        const auto port = reservation.serverPort();
        reservation.close();
        const auto pipeName = "LLRemote-test-" + id();
        auto env = QProcessEnvironment::systemEnvironment();
        const auto putFile = [&](const QString& name, const QByteArray& bytes) {
            QFile file(temporary.filePath(name));
            assert(file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size());
            return file.fileName();
        };
        env.insert("LLREMOTE_ANNOTATION_CERT", putFile("cert.pem", serverKeys.certificate));
        env.insert("LLREMOTE_ANNOTATION_KEY", putFile("key.pem", serverKeys.key));
        env.insert("LLREMOTE_ANNOTATION_STATE", statePath);
        env.insert("LLREMOTE_ANNOTATION_BIND", "127.0.0.1");
        env.insert("LLREMOTE_ANNOTATION_PORT", QString::number(port));
        env.insert("LLREMOTE_ANNOTATION_OUTPUT", "no-such-display");
        env.insert("LLREMOTE_DISPLAY_PREFLIGHT", "1");
        // Stop after device validation, before creating any cover or input hooks.
        env.insert("LLREMOTE_PRIVACY_WALLPAPERS", temporary.filePath("missing-wallpapers"));
        env.insert("LLREMOTE_ANNOTATION_PARENT", QString::number(app.applicationPid()));
        env.insert("LLREMOTE_ANNOTATION_HOST", "1");
        env.insert("LLREMOTE_PIPE_NAME", pipeName);
        env.insert("LLREMOTE_MOONLIGHT_DATA_DIR", temporary.path());
        QProcess helper;
        helper.setWorkingDirectory(executable.absolutePath());
        helper.setProcessEnvironment(env);
        helper.start(executable.absoluteFilePath(), {"--ll-annotation-host"});
        assert(helper.waitForStarted());
        QByteArray lines;
        assert(waitFor([&] {
            lines += helper.readAllStandardOutput();
            return lines.contains("LLREMOTE_ANNOTATION_READY");
        }, 8000));
        endpoint(port);
        LLRemoteInput::watching.store(false);
        for (int i = 0; i < 2; ++i) {
            startSession(&computer, window, 1920, 1080, i == 1);
            assert(applyPrivacy({{"mode", "wallpaper"}, {"wallpaper", 3}}));
            assert(waitFor([] { return !privacyStatus()["pending"].toBool(); }));
            fprintf(stdout, "Packaged helper: %s\n", QJsonDocument(privacyStatus()).toJson(QJsonDocument::Compact).constData());
            fflush(stdout);
            assert(privacyStatus()["available"].toBool());
            assert(privacyStatus()["error"] == QJsonValue(privacyMessage("inactive")));
            if (i == 1) {
                QJsonObject controlReply;
                const auto controlRequest = [&](const QString& action, const QJsonObject& payload) {
                    QLocalSocket local;
                    local.connectToServer(pipeName);
                    if (!local.waitForConnected(2000)) return false;
                    local.write(QJsonDocument(QJsonObject{{"version",1},{"action",action},
                        {"payload",payload},{"token",QString::fromUtf8(fixtureToken)}}).toJson(QJsonDocument::Compact)+'\n');
                    local.flush();
                    if (!local.canReadLine() && !local.waitForReadyRead(3000)) return false;
                    controlReply = QJsonDocument::fromJson(local.readLine()).object();
                    return controlReply.value("ok").toBool();
                };
                for (int tick = 0; tick < 30; ++tick) {
                    if (!controlRequest("privacyLease", {{"active", tick > 1 && tick < 28}})) {
                        helper.waitForFinished(2000);
                        fprintf(stdout, "Lease failed tick=%d running=%d exit=0x%08x\n", tick,
                            helper.state() == QProcess::Running, unsigned(helper.exitCode()));
                        fflush(stdout);
                        stopSession();
                        return 2;
                    }
                    assert(controlReply["hostAudio"] == QJsonValue(tick > 1 && tick < 28));
                    if (tick == 5) assert(controlRequest("annotationOutput", {{"output","absent-display-2"}}));
                    if (tick == 6) {
                        assert(privacyStatus()["virtualPrivacy"].toBool());
                        assert(applyPrivacy({{"mode", "wake"}, {"wallpaper", 1}}));
                        assert(waitFor([&] {
                            return controlRequest("status", {}) && !controlReply["privacyDisplayRequest"].toObject().isEmpty();
                        }));
                        const auto change = controlReply["privacyDisplayRequest"].toObject();
                        assert(!change["turnOff"].toBool() && controlReply["privacyActive"].toBool());
                        assert(controlRequest("privacyDisplayResult", {{"id", change["id"]}, {"success", false}, {"output", ""}}));
                        assert(!controlReply["privacyActive"].toBool());
                        assert(waitFor([] { return !privacyStatus()["pending"].toBool(); }));
                        assert(privacyStatus()["physicalPending"].toBool());
                    }
                    if (tick == 7) {
                        const auto reason = digitizerError();
                        assert(applyPrivacy({{"mode", "wallpaper"}, {"wallpaper", 3}}));
                        assert(waitFor([] { return !privacyStatus()["pending"].toBool(); }));
                        const auto reply = privacyStatus();
                        fprintf(stdout, "Live device check: %s\n", QJsonDocument(reply).toJson(QJsonDocument::Compact).constData());
                        fflush(stdout);
                        assert(reply["mode"] == QJsonValue("disabled"));
                        assert(reply["error"] == QJsonValue(privacyMessage(reason.isEmpty() ? QStringLiteral("wallpaper") : reason)));
                    }
                    QThread::msleep(1000);
                    assert(privacyStatus()["available"].toBool());
                }
                fprintf(stdout, "Same helper survived 30 leases and output update\n");
                fflush(stdout);
            }
            stopSession();
        }
        QLocalSocket ipc;
        ipc.connectToServer(pipeName);
        assert(ipc.waitForConnected(3000));
        ipc.write(QJsonDocument(QJsonObject{{"version",1},{"action","disconnect"},{"token",QString::fromUtf8(fixtureToken)}}).toJson(QJsonDocument::Compact)+'\n');
        ipc.flush();
        assert(helper.waitForFinished(5000) && helper.exitCode() == 0);
        lines += helper.readAllStandardOutput();
        for (const auto code : {"TCP", "TLS", "READY", "INACTIVE"})
            assert(lines.count(QByteArray("LLREMOTE_CHANNEL_") + code) == 2);
        endpoint(fixturePort.load());
    }
    assert(fixtureDisplayRequests.load() == 0);
    assert(!LLRemoteBridge::reportLaunchFailure(503));
    qputenv("LLREMOTE_DISPLAY_RECOVERY", "1");
    assert(!LLRemoteBridge::reportLaunchFailure(401) && !LLRemoteBridge::reportLaunchFailure(403));
    assert(LLRemoteBridge::reportLaunchFailure(503) && LLRemoteBridge::launchFailure == 75);
    assert(LLRemoteBridge::reportLaunchFailure(408) && LLRemoteBridge::launchFailure == 76);
    LLRemoteBridge::launchFailure = 0;
    privacyAction.store(8);
    prepareHostDisplay(&computer);
    qunsetenv("LLREMOTE_DISPLAY_RECOVERY");
    assert(fixtureDisplayRequests.load() == 1 && releaseTicks.load() == 20);
    fprintf(stdout, "Display recovery preflight waited for previous stream release before acknowledgement\n");
    {
        VideoWatch watch;
        frameCaptured();
        watch.start(0, false);
        for (int i = 1; i <= 8; ++i) {
            frameRendered();
            assert(!watch.tick(750*i, true, true)); // static desktop
        }
        assert(watch.state == "rendering");
        for (int i = 9; i <= 12; ++i) {
            mouseMoved();
            frameRendered();
            assert(watch.tick(750*i, true, true) == (i == 12));
        }
        assert(!watch.tick(10000, true, true) && watch.state == "refreshing");
        watch.start(11000, true);
        for (int i = 1; i <= 8; ++i) assert(!watch.tick(11000 + 750*i, true, true));
        assert(watch.state == "stalled");
        for (int i = 1; i <= 2; ++i) {
            frameCaptured(); frameRendered(); mouseMoved();
            assert(!watch.tick(18000 + 750*i, true, true));
        }
        assert(watch.state == "rendering");
        watch.start(20000, false);
        for (int i = 1; i <= 4; ++i) assert(!watch.tick(20000 + 750*i, true, false));
        assert(watch.action == VideoAction::Reset && watch.retried);
        assert(!watch.noFramesAfterWake(23000));
        watch.start(0, false, 1);
        for (int i = 1; i <= 2; ++i) {
            frameRendered();
            assert(!watch.tick(750*i, false, true));
        }
        assert(watch.state.isEmpty() && watch.wakeId == 1);
        for (int i = 3; i <= 6; ++i) assert(!watch.tick(750*i, false, true));
        assert(watch.state == "resetting" && watch.action == VideoAction::Reset);
        assert(!watch.noFramesAfterWake(4500) && watch.wakeId == 1);
        for (int i = 7; i <= 10; ++i) assert(!watch.tick(750*i, false, true));
        assert(!watch.noFramesAfterWake(7500));
        for (int i = 11; i <= 14; ++i) assert(!watch.tick(750*i, false, true));
        assert(watch.noFramesAfterWake(10500));
        // IPC may run before the worker's first timer callback after resume.
        const auto paused = watch;
        assert(paused.noFramesAfterWake(15000) && !paused.noFramesAfterWake(15001));
        frameRendered();
        assert(!watch.noFramesAfterWake(10600)); // veto before the next 750 ms sample
        assert(!watch.tick(11250, false, true));
        frameRendered();
        assert(!watch.tick(12000, false, true) && watch.state.isEmpty());
        for (int i = 21; i <= 32; ++i) assert(!watch.tick(750*i, false, true));
        assert(!watch.noFramesAfterWake(24000) && watch.state.isEmpty());
        watch.start(0, false, 2);
        for (int i = 1; i <= 8; ++i) {
            mouseMoved(); frameRendered();
            assert(!watch.tick(750*i, false, true));
        }
        assert(watch.state == "stalled" && !watch.noFramesAfterWake(6000));
        watch.start(0, false, 3);
        for (int i = 1; i <= 20; ++i) {
            frameRendered();
            assert(!watch.tick(750*i, false, true));
        }
        assert(!watch.retried && watch.state.isEmpty());
        watch.start(0, false, 4);
        for (int i = 1; i <= 3; ++i) assert(!watch.tick(750*i, false, true));
        assert(!watch.tick(16000, false, true));
        assert(!watch.retried && watch.state == "stalled" && !watch.noFramesAfterWake(16000));
        watch.start(0, false, 5);
        watch.physicalRefresh = true;
        for (int i = 1; i <= 8; ++i) assert(watch.tick(750*i, false, true) == (i == 8));
        assert(watch.state == "refreshing" && !watch.noFramesAfterWake(6000));
        watch.resumeAfterRefresh(7000);
        for (int i = 1; i <= 12; ++i) {
            if (i >= 7) frameRendered();
            assert(!watch.tick(7000 + 750*i, false, true));
            assert(!watch.noFramesAfterWake(7000 + 750*i));
        }
        assert(watch.state.isEmpty() && watch.wakeId == 5);
        fprintf(stdout, "Physical return: late stall, decoder retry, live veto, repeated and idle frames passed\n");
        fprintf(stdout, "Static desktop, repeated frame, render stall, legacy host and bounded recovery passed\n");
    }
    fprintf(stdout, "Authenticated display preflight completes before GameStream launch\n"); fflush(stdout);
    LLRemoteInput::watching.store(false);
    startSession(&computer, window, 1920, 1080, true);
    assert(applyPrivacy({{"mode", "wallpaper"}, {"wallpaper", 3}}));
    fixtureClock.restart();
    while (privacyStatus()["pending"].toBool() && fixtureClock.elapsed() < 5000) QThread::msleep(5);
    assert(privacyStatus()["available"].toBool() && !privacyStatus()["pending"].toBool());
    assert(privacyStatus()["mode"] == QJsonValue("disabled"));
    assert(privacyStatus()["error"] == QJsonValue(privacyMessage("inactive")));
    assert(!status()["available"].toBool());
    assert(privacyStatus()["virtualPrivacy"].toBool());
    assert(privacyStatus()["refreshAvailable"].toBool());
    assert(!applyPrivacy({{"mode", "refresh"}, {"wallpaper", 3}}));
    assert(!hostAudioRequested.load());
    privacyAction.store(1);
    assert(waitFor([&] { return hostAudioRequested.load(); }));
    const auto switchDisplay = [&](const QString& mode, int outcome, const QString& expected, const QString& error) {
        privacyAction.store(outcome);
        assert(applyPrivacy({{"mode", mode}, {"wallpaper", 3}}));
        assert(waitFor([] { return !privacyStatus()["pending"].toBool(); }));
        const auto reply = privacyStatus();
        assert(reply["mode"].toString() == expected);
        assert(reply["error"].toString() == privacyMessage(error));
    };
    switchDisplay("off", 2, "off", {});
    const auto videoWindow = SDL_GetWindowID(window);
    assert(takeVideoAction(videoWindow + 1) == VideoAction::None);
    assert(takeVideoAction(videoWindow) == VideoAction::Keyframe);
    assert(takeVideoAction(videoWindow) == VideoAction::None);
    // With no rendered frames the real client timer must request exactly
    // one refresh over TLS. It must not release privacy or loop on failure.
    assert(waitFor([&] { return refreshRequests.load() == 1 && !privacyStatus()["pending"].toBool(); }));
    assert(privacyStatus()["mode"] == QJsonValue("off"));
    assert(takeVideoAction(videoWindow) == VideoAction::Reset);
    assert(waitFor([] { return privacyStatus()["videoState"] == QJsonValue("stalled"); }));
    assert(privacyStatus()["wakeId"].toInt() == 0 && !privacyStatus()["noFramesAfterWake"].toBool());
    assert(refreshRequests.load() == 1);
    switchDisplay("refresh", 3, "off", "refreshFailed");
    assert(refreshRequests.load() == 2);
    assert(privacyStatus()["virtualActive"].toBool());
    assert(takeVideoAction(videoWindow) == VideoAction::Reset);
    switchDisplay("disabled", 3, "disabled", "physicalPending");
    assert(privacyStatus()["physicalPending"].toBool());
    assert(privacyStatus()["wakeId"].toInt() == 0);
    switchDisplay("wake", 2, "disabled", {});
    assert(!privacyStatus()["physicalPending"].toBool());
    assert(!privacyStatus()["virtualActive"].toBool());
    assert(takeVideoAction(videoWindow) == VideoAction::Keyframe);
    const int wake = privacyStatus()["wakeId"].toInt();
    assert(wake > 0);
    assert(waitFor([] { return privacyStatus()["videoState"] == QJsonValue("resetting"); }));
    assert(takeVideoAction(videoWindow) == VideoAction::Reset);
    assert(waitFor([&] { return physicalRefreshes.load() == 1 && !privacyStatus()["pending"].toBool(); }));
    assert(takeVideoAction(videoWindow) == VideoAction::Keyframe);
    assert(waitFor([] { return privacyStatus()["noFramesAfterWake"].toBool(); }, 8000));
    assert(privacyStatus()["wakeId"].toInt() == wake && refreshRequests.load() == 2 && physicalRefreshes.load() == 1);
    frameRendered();
    assert(!privacyStatus()["noFramesAfterWake"].toBool());
    switchDisplay("off", 6, "disabled", "virtualFailed");
    assert(privacyStatus()["wakeId"].toInt() == 0);
    switchDisplay("off", 3, "disabled", "virtualFailed");
    switchDisplay("off", 7, "disabled", "encoderFailed");
    QThread::msleep(3100); // allow the previous manual refresh cooldown to expire
    switchDisplay("off", 2, "off", {});
    switchDisplay("refresh", 7, "off", "encoderStalled");
    assert(privacyStatus()["virtualActive"].toBool());
    privacyAction.store(4);
    assert(waitFor([] { return privacyStatus()["error"] == QJsonValue(privacyMessage("localRelease")); }));
    assert(privacyStatus()["wakeId"].toInt() == 0);
    assert(takeVideoAction(videoWindow) == VideoAction::None);
    assert(!applyPrivacy({{"mode", "refresh"}, {"wallpaper", 3}}));
    switchDisplay("off", 2, "disabled", "localRelease");
    assert(privacyRequests.load() == 7);
    privacyAction.store(5);
    assert(waitFor([&] { return !hostAudioRequested.load(); }));
    QThread::msleep(80);
    privacyAction.store(0);
    fprintf(stdout, "Virtual privacy: delayed approval, stale request, off, wake, failed capture, retry, emergency release passed\n");
    stopSession();
    fprintf(stdout, "Privacy toggle connects from normal mode and reports the host reply\n"); fflush(stdout);
    LLRemoteInput::watching.store(true);
    startSession(&computer, window, 1920, 1080);
    fixtureClock.restart();
    while (!status()["available"].toBool() && fixtureClock.elapsed() < 5000) QThread::msleep(5);
    fprintf(stdout, "Production client status: %s\n", QJsonDocument(status()).toJson(QJsonDocument::Compact).constData());
    fflush(stdout);
    assert(status()["available"].toBool());
    assert(status()["message"].toString().isEmpty());
    assert(ipcStatus()["available"]==QJsonValue(true));
    assert(ipcStatus()["phase"]==QJsonValue("ready"));
    fixtureAnnotationOutput.store(1);
    fixtureClock.restart();
    while (status()["available"].toBool() && fixtureClock.elapsed() < 5000) QThread::msleep(5);
    assert(!status()["available"].toBool() && privacyStatus()["available"].toBool());
    fixtureAnnotationOutput.store(2);
    fixtureClock.restart();
    while (!status()["available"].toBool() && fixtureClock.elapsed() < 5000) QThread::msleep(5);
    assert(status()["available"].toBool() && privacyStatus()["available"].toBool());
    Overlay::OverlayManager overlay;
    const auto setToolbar = [&](bool open) {
        return apply({{"kind", "annotationToolbar"}, {"open", open}}, window, overlay);
    };
    const auto waitForStrokes = [&](int count) {
        fixtureClock.restart();
        while ((fixtureStrokes.load() != count || status()["strokes"].toInt() != count) &&
               fixtureClock.elapsed() < 5000) QThread::msleep(5);
        assert(fixtureStrokes.load() == count && status()["strokes"].toInt() == count);
    };
    SDL_Event press{}; press.type=SDL_MOUSEBUTTONDOWN; press.button.button=SDL_BUTTON_LEFT; press.button.x=200; press.button.y=300;
    SDL_Event release=press; release.type=SDL_MOUSEBUTTONUP;
    SDL_Event right = press; right.button.button = SDL_BUTTON_RIGHT;
    SDL_Event escape{}; escape.type = SDL_KEYDOWN; escape.key.keysym.sym = SDLK_ESCAPE;
    SDL_Event wheel{}; wheel.type = SDL_MOUSEWHEEL; wheel.wheel.y = 1;
    assert(!handleEvent(press, window, overlay) && !handleEvent(wheel, window, overlay));
    assert(status()["zoom"] == QJsonValue(1));
    SDL_SetHint(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, "0");
    assert(setToolbar(true));
    assert(ipcStatus()["toolbarOpen"].toBool() && status()["tool"] == QJsonValue("pen"));
    assert(SDL_GetHintBoolean(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, SDL_FALSE) == SDL_TRUE);
    const auto drawStroke = [&] {
        assert(handleEvent(press, window, overlay));
        assert(handleEvent(release, window, overlay));
    };
    drawStroke(); drawStroke();
    waitForStrokes(2);
    assert(handleEvent(right, window, overlay));
    waitForStrokes(1);
    assert(apply({{"kind", "view"}, {"action", "zoomIn"}}, window, overlay));
    assert(apply({{"kind", "annotation"}, {"action", "pan"}}, window, overlay));
    assert(handleEvent(press, window, overlay));
    SDL_Event motion{}; motion.type = SDL_MOUSEMOTION; motion.motion.x = 250; motion.motion.y = 300;
    assert(handleEvent(motion, window, overlay));
    assert(handleEvent(release, window, overlay));
    assert(view.panX != 0);
    assert(handleEvent(escape, window, overlay));
    waitForStrokes(0);
    assert(status()["toolbarOpen"].toBool() && status()["zoom"] == QJsonValue(1.25));
    assert(apply({{"kind", "annotation"}, {"action", "pen"}}, window, overlay));
    drawStroke(); waitForStrokes(1);
    assert(setToolbar(false));
    assert(!ipcStatus()["toolbarOpen"].toBool());
    assert(SDL_GetHintBoolean(SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, SDL_TRUE) == SDL_FALSE);
    assert(!handleEvent(right, window, overlay) && !handleEvent(escape, window, overlay));
    assert(!handleEvent(wheel, window, overlay));
    assert(status()["strokes"] == QJsonValue(1) && status()["zoom"] == QJsonValue(1.25));
    assert(setToolbar(true));
    fprintf(stdout,"Client toolbar drawing, pan, right-click undo, Esc clear and close passed\n"); fflush(stdout);
    LLRemoteInput::watching.store(false); viewingChanged(false);
    fixtureClock.restart();
    while (fixtureStrokes.load()!=0 && fixtureClock.elapsed()<5000) QThread::msleep(5);
    assert(fixtureStrokes.load()==0 && !status()["available"].toBool() && !status()["toolbarOpen"].toBool());
    fprintf(stdout,"Client returned to normal\n"); fflush(stdout);
    LLRemoteInput::watching.store(true); viewingChanged(true);
    fixtureClock.restart();
    while (!status()["available"].toBool() && fixtureClock.elapsed()<5000) QThread::msleep(5);
    assert(status()["available"].toBool());
    fprintf(stdout,"Client resumed viewing\n"); fflush(stdout);
    assert(setToolbar(true));
    assert(apply({{"kind", "annotation"}, {"action", "retry"}}, window, overlay));
    assert(!status()["available"].toBool());
    fixtureClock.restart();
    while (!status()["available"].toBool() && fixtureClock.elapsed()<5000) QThread::msleep(5);
    assert(status()["available"].toBool());
    fprintf(stdout,"Client retry succeeded\n"); fflush(stdout);
    stopSession(); computer.serverCert=foreign.cert;
    startSession(&computer,window,1920,1080); fixtureClock.restart();
    while(status()["phase"].toString()!="failed" && fixtureClock.elapsed()<5000) QThread::msleep(5);
    assert(!status()["available"].toBool() && status()["phase"]==QJsonValue("failed"));
    stopSession(); computer.serverCert=serverKeys.cert;
    qputenv("LLREMOTE_ANNOTATION_ENDPOINT","{\"address\":\"127.0.0.1\",\"httpPort\":65535}");
    assert(!annotationAddress(computer.activeAddress,selected));
    startSession(&computer,window,1920,1080); assert(status()["phase"]==QJsonValue("failed"));
    qputenv("LLREMOTE_ANNOTATION_ENDPOINT","not-json"); assert(!annotationAddress(computer.activeAddress,selected));
    qputenv("LLREMOTE_ANNOTATION_ENDPOINT","{\"address\":\"2001:db8::1\",\"httpPort\":50000}");
    assert(annotationAddress(computer.activeAddress,selected) && selected.address()=="2001:db8::1" && selected.port()==50000);
    endpoint(fixturePort.load());
    stopSession(); fixtureStop.store(true); assert(serverThread->wait(5000)); delete serverThread;

    // A refused port must surface a fixed error instead of the initial status.
    startSession(&computer, window, 1920, 1080);
    fixtureClock.restart();
    while (status()["phase"].toString()!="failed" && fixtureClock.elapsed()<5000) QThread::msleep(5);
    assert(status()["phase"]==QJsonValue("failed"));
    assert(status()["message"].toString().contains(QStringLiteral("拒绝标注")));
    assert(applyPrivacy({{"mode", "retry"}, {"wallpaper", 1}}));
    fixtureClock.restart();
    while (!privacyStatus()["error"].toString().contains(QStringLiteral("网络错误")) &&
           fixtureClock.elapsed() < 5000) QThread::msleep(5);
    assert(privacyStatus()["error"].toString().contains(QStringLiteral("拒绝隐私屏")));
    assert(setToolbar(true));
    assert(status()["tool"] == QJsonValue("pan"));
    assert(!apply({{"kind", "annotation"}, {"action", "pen"}}, window, overlay));
    assert(handleEvent(wheel, window, overlay) && status()["zoom"].toDouble() > 1);
    fprintf(stdout,"Client refused port reported\n"); fflush(stdout);
    stopSession();

    // A TCP peer that never speaks TLS must time out with a stable diagnosis.
    fixtureStop.store(false); fixturePort.store(0);
    auto slowThread=QThread::create([&] {
        QTcpServer slow; slow.setProxy(QNetworkProxy::NoProxy);
        assert(slow.listen(QHostAddress::LocalHost,0)); fixturePort.store(slow.serverPort());
        QObject::connect(&slow,&QTcpServer::newConnection,&slow,[&] { while (auto socket=slow.nextPendingConnection()) QObject::connect(socket,&QTcpSocket::disconnected,socket,&QObject::deleteLater); });
        QEventLoop loop; QTimer timer;
        QObject::connect(&timer,&QTimer::timeout,&timer,[&] { if(fixtureStop.load()) loop.quit(); });
        timer.start(10); loop.exec();
    });
    slowThread->start(); fixtureClock.restart();
    while(!fixturePort.load() && fixtureClock.elapsed()<5000) QThread::msleep(1);
    assert(fixturePort.load()>PortOffset);
    endpoint(fixturePort.load());
    startSession(&computer,window,1920,1080);
    fixtureClock.restart();
    while(status()["phase"].toString()!="tls" && fixtureClock.elapsed()<5000) QThread::msleep(5);
    assert(status()["phase"]==QJsonValue("tls"));
    fixtureClock.restart();
    while(status()["phase"].toString()!="failed" && fixtureClock.elapsed()<12000) QThread::msleep(5);
    assert(status()["phase"]==QJsonValue("failed"));
    assert(status()["message"].toString().contains(QStringLiteral("握手超时")));
    QThread::msleep(200); assert(status()["phase"]==QJsonValue("failed"));
    assert(ipcStatus()["phase"]==QJsonValue("failed"));
    assert(ipcStatus()["message"].toString().contains(QStringLiteral("握手超时")));
    stopSession(); fixtureStop.store(true); assert(slowThread->wait(5000)); delete slowThread;
    SDL_DestroyWindow(window); SDL_Quit();
    qunsetenv("LLREMOTE_ANNOTATION_ENDPOINT");
    QTimer::singleShot(0,&app,&QCoreApplication::quit); app.exec();
    fprintf(stdout, "Annotation document, geometry, owner isolation, mutual TLS, UUID/replay/revocation, production client without main Qt events, stroke echo, mode cycle, retry, refused port and TLS timeout passed.\n");
    return 0;
}
