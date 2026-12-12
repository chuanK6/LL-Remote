#ifdef NDEBUG
#undef NDEBUG
#endif
#include <cassert>
#include <QCoreApplication>
#include <QTemporaryDir>
#include <QDir>
#include <QImage>
#include <QThread>
#include <openssl/pem.h>
#include <openssl/x509.h>
#include <openssl/rsa.h>
#define SDL_MAIN_HANDLED
// Exercise the production TLS server without a desktop window or Sunshine.
#include "app/llremote/llannotationhost.cpp"
// Also exercise the production client thread; identity/rendering boundaries use
// isolated fixtures and never load personal Moonlight settings or a desktop.
#include "app/llremote/llannotation.cpp"
#include "app/llremote/llremotebridge.cpp"
extern "C" bool LiGetEstimatedRttInfo(uint32_t*, uint32_t*) { return false; }
static QSslConfiguration fixtureClientSsl;
IdentityManager::IdentityManager() {}
IdentityManager* IdentityManager::get() { static IdentityManager identity; return &identity; }
QSslConfiguration IdentityManager::getSslConfig() { return fixtureClientSsl; }
Overlay::OverlayManager::OverlayManager() {}
Overlay::OverlayManager::~OverlayManager() {}
void Overlay::OverlayManager::setOverlayPixels(Overlay::OverlayType, SDL_Surface* pixels) { if (pixels) SDL_FreeSurface(pixels); }

struct Credentials {
    QByteArray certificate, key;
    QSslCertificate cert;
    QSslKey privateKey;
};
Credentials makeCredentials() {
    auto key = EVP_RSA_gen(2048);
    auto certificate = X509_new();
    assert(key && certificate);
    X509_set_version(certificate, 2);
    ASN1_INTEGER_set(X509_get_serialNumber(certificate), 1);
    X509_gmtime_adj(X509_getm_notBefore(certificate), -60);
    X509_gmtime_adj(X509_getm_notAfter(certificate), 86400);
    X509_set_pubkey(certificate, key);
    auto name = X509_get_subject_name(certificate);
    X509_NAME_add_entry_by_txt(name, "CN", MBSTRING_ASC, reinterpret_cast<const unsigned char*>("LL annotation fixture"), -1, -1, 0);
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
    QCoreApplication app(argc, argv);
    using namespace LLAnnotation;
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

    const auto serverKeys = makeCredentials(), paired = makeCredentials(), foreign = makeCredentials();
    const auto host = id();
    QJsonArray pairedDevices{QJsonObject{{"cert", QString::fromUtf8(paired.certificate)}, {"enabled", "true"}}};
    QJsonObject state{{"root", QJsonObject{{"uniqueid", host}, {"named_devices", pairedDevices}}}};
    assert(trustedCertificate(paired.cert, state)); assert(!trustedCertificate(foreign.cert, state));
    auto disabled = state; auto root = disabled["root"].toObject(); auto devices = root["named_devices"].toArray(); auto device = devices[0].toObject(); device["enabled"] = "false"; devices[0] = device; root["named_devices"] = devices; disabled["root"] = root;
    assert(!trustedCertificate(paired.cert, disabled));
    QTemporaryDir temporary(QDir::currentPath() + "/tls-fixture-XXXXXX"); assert(temporary.isValid());
    const auto statePath = temporary.filePath("sunshine_state.json");
    const auto save = [&](const QJsonObject& value) { QFile file(statePath); assert(file.open(QIODevice::WriteOnly)); file.write(QJsonDocument(value).toJson()); };
    save(state);
    Server server; server.statePath = statePath;
    server.ssl = QSslConfiguration::defaultConfiguration(); server.ssl.setProtocol(QSsl::TlsV1_2OrLater);
    server.ssl.setLocalCertificate(serverKeys.cert); server.ssl.setPrivateKey(serverKeys.privateKey);
    server.ssl.setPeerVerifyMode(QSslSocket::VerifyPeer);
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
    write(begin, 1); assert(waitFor([&] { return server.document.strokeCount() == 1 && replies.size() == 2; }));
    const auto assignedOwner = replies[0].toObject()["owner"].toString();
    assert(validId(assignedOwner) && assignedOwner != owner);
    assert(replies[1].toObject()["owner"] == QJsonValue(assignedOwner));
    Document receiver; assert(receiver.apply(assignedOwner, replies[1].toObject()));
    assert(receiver.snapshot() == server.document.snapshot());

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
    assert(waitFor([&] { return replies.size() >= 3; }));
    assert(server.document.strokeCount() == 1 && client.state() == QAbstractSocket::ConnectedState);
    outsider.abort(); assert(waitFor([&] { return server.peers.size() == 1; }));
    // Revocation is enforced on the next request, as well as the heartbeat.
    save(disabled); write({{"op", "ping"}}, 2);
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
    std::atomic<bool> fixtureStop{false};
    auto serverThread = QThread::create([&] {
        Server isolated; isolated.statePath = statePath; isolated.ssl = server.ssl;
        assert(isolated.listen(QHostAddress::LocalHost, 0));
        fixturePort.store(isolated.serverPort());
        QEventLoop loop; QTimer timer;
        QObject::connect(&timer, &QTimer::timeout, &timer, [&] { fixtureStrokes.store(isolated.document.strokeCount()); if (fixtureStop.load()) loop.quit(); });
        timer.start(10); loop.exec();
    });
    save(state); serverThread->start();
    QElapsedTimer fixtureClock; fixtureClock.start();
    while (!fixturePort.load() && fixtureClock.elapsed() < 5000) QThread::msleep(1);
    assert(fixturePort.load() > PortOffset);
    SDL_SetHint(SDL_HINT_VIDEODRIVER, "dummy");
    assert(SDL_Init(SDL_INIT_VIDEO | SDL_INIT_EVENTS) == 0);
    auto window = SDL_CreateWindow("isolated annotation fixture", 0, 0, 800, 600, SDL_WINDOW_HIDDEN);
    assert(window);
    const auto fixturePipe=QStringLiteral("LLRemote-annotation-test-")+id();
    const QByteArray fixtureToken(64,'a');
    qputenv("LLREMOTE_PIPE_NAME",fixturePipe.toUtf8()); qputenv("LLREMOTE_SESSION_TOKEN",fixtureToken);
    qputenv("LLREMOTE_VIEWING","1"); qunsetenv("LLREMOTE_ANNOTATION_HOST");
    LLRemoteBridge::start();
    const auto ipcStatus=[&] {
        QLocalSocket pipe; pipe.connectToServer(fixturePipe);
        assert(pipe.waitForConnected(5000));
        pipe.write(QJsonDocument(QJsonObject{{"version",1},{"token",QString::fromUtf8(fixtureToken)},{"action","status"}}).toJson(QJsonDocument::Compact)+'\n');
        pipe.flush(); assert(pipe.waitForReadyRead(5000));
        QByteArray response=pipe.readAll();
        while(!response.contains('\n')) { assert(pipe.waitForReadyRead(5000)); response+=pipe.readAll(); }
        const auto value=QJsonDocument::fromJson(response.split('\n')[0]).object();
        assert(value["ok"]==QJsonValue(true)); return value["annotation"].toObject();
    };
    // Discovery prefers an unreachable alternate route; the LL-selected route
    // must still authenticate and exchange strokes with the requested endpoint.
    NvComputer computer; computer.activeAddress = NvAddress("192.0.2.10", 47989);
    const auto endpoint=[&](int port) { qputenv("LLREMOTE_ANNOTATION_ENDPOINT",QJsonDocument(QJsonObject{{"address","127.0.0.1"},{"httpPort",port-PortOffset}}).toJson(QJsonDocument::Compact)); };
    endpoint(fixturePort.load());
    NvAddress selected;
    assert(annotationAddress(computer.activeAddress,selected));
    assert(selected.address()=="127.0.0.1" && selected.port()==fixturePort.load()-PortOffset);
    computer.uuid = host; computer.serverCert = serverKeys.cert;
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
