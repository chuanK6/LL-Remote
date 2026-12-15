using namespace LLSharing;
assert(!safePath("../x") && !safePath("dir\\x") && !safePath("a:b") && !safePath("con.txt"));
assert(!safePath("a/.. /b") && !safePath("C:/x") && !safePath("/x"));
const QString here = temporary.filePath("本地"), there = temporary.filePath("远端");
assert(QDir().mkpath(here + "/目录/空") && QDir().mkpath(there));
QByteArray payload(2*MiB + 731,'A');
for (int n=0; n<payload.size(); ++n) payload[n] = char(n%251);
auto put = [](QString path, QByteArray data) {
    QFile f(path); assert(f.open(QIODevice::WriteOnly)); assert(f.write(data)==data.size());
};
auto get = [](QString path) {
    QFile f(path); assert(f.open(QIODevice::ReadOnly)); return f.readAll();
};
put(here + "/目录/测试.bin",payload);
put(here + "/目录/零.txt",{});
{
    FileJob corrupt;
    assert(corrupt.openTarget(there,"错误.bin",3) && corrupt.append("abc"));
    assert(corrupt.finish("wrong").isEmpty());
}
assert(QDir(there).isEmpty());
assert(!locations().isEmpty());
for (const auto& place : locations()) {
    assert(inside(Computer,place.key)==place.path);
    assert(inside(Computer,place.key+"/../escape").isEmpty());
}
QPointer<SharingWindow> receiver, clipReceiver;
server.setSharing(true,true);
bool useComputer = true;
server.share = [&](QSslSocket* s, bool clip) {
    auto& endpoint = clip ? clipReceiver : receiver;
    endpoint = new SharingWindow(s,true,clip);
    if (!useComputer) endpoint->root = there;
    endpoint->authorize();
};
auto connectShare = [&](QSslSocket& s,QString session,QString channel="files") {
    s.setSslConfiguration(clientConfig);
    QObject::connect(&s,qOverload<const QList<QSslError>&>(&QSslSocket::sslErrors),&s,[&s](const QList<QSslError>& errors) { s.ignoreSslErrors(errors); });
    s.connectToHostEncrypted("127.0.0.1",server.serverPort());
    assert(waitFor([&]{return s.isEncrypted();}));
    s.write(QJsonDocument(QJsonObject{{"op","share"},{"channel",channel},{"version",1},{"seq",0},{"host",host},{"session",session}}).toJson(QJsonDocument::Compact)+'\n');
};
QSslSocket bad;
connectShare(bad,id());
assert(waitFor([&]{ return bad.state()==QAbstractSocket::UnconnectedState; }));
assert(!receiver && server.peers.size()==1);
assert(server.capabilities()["clipboard"].toBool() && server.capabilities()["files"].toBool());
QSslSocket browsing;
SharingWindow explorer(&browsing,false);
connectShare(browsing,owner);
assert(waitFor([&]{return explorer.authorized && explorer.listId.isEmpty();}));
assert(!receiver->isVisible() && !explorer.remote.places.isEmpty());
assert(explorer.remote.places.size()==explorer.local.places.size());
if (qEnvironmentVariableIsSet("LL_TEST_PREVIEW")) {
    for (auto* title : explorer.findChildren<QLabel*>("heading")) {
        auto* name = static_cast<ElidedLabel*>(title);
        name->setFullText(name==explorer.remoteName ? "设计工作站" : "我的电脑");
    }
    // Screenshots use neutral display labels, without host-specific drive names or dates.
    for (auto* pane : {&explorer.local,&explorer.remote}) {
        pane->list->clear();
        explorer.addItem(*pane,"Desktop",true,0,0,"桌面");
        explorer.addItem(*pane,"Documents",true,0,0,"我的文档");
        explorer.addItem(*pane,"Pictures",true,0,0,"图片");
        explorer.addItem(*pane,"Downloads",true,0,0,"下载");
    }
    explorer.resize(1200,740);
    explorer.show();
    QCoreApplication::processEvents();
    assert(!explorer.local.list->isColumnHidden(1));
    assert(explorer.grab().save("transfer-preview.png"));
    explorer.remoteName->setFullText(QString("很长的远端电脑名称").repeated(7));
    explorer.addItem(explorer.local,QString("设计方案 & 说明 - ").repeated(8)+"2026.pdf",false,3456700);
    explorer.local.list->scrollToBottom();
    explorer.resize(850,500);
    QCoreApplication::processEvents();
    assert(explorer.size()==QSize(850,500));
    assert(explorer.remoteName->text().contains(QChar(0x2026)));
    assert(explorer.local.list->isColumnHidden(1) && explorer.local.list->columnWidth(0)>=180);
    assert(explorer.grab().save("transfer-narrow.png"));
    explorer.hide();
}
assert(!explorer.remote.create->isEnabled());
QSslSocket clip;
SharingWindow clipSender(&clip,false,true);
connectShare(clip,owner,"clipboard");
assert(waitFor([&]{return clipSender.authorized && clipReceiver;}));
assert(!clipReceiver->isVisible() && !clipSender.isVisible());
server.setSharing(true,false);
assert(waitFor([&]{return explorer.stopped && !server.peers[0]->transfer;}));
assert(clip.isEncrypted() && !clipSender.stopped);
QSslSocket blocked;
connectShare(blocked,owner);
assert(waitFor([&]{return blocked.state()==QAbstractSocket::UnconnectedState;}));
server.setSharing(true,true);
useComputer = false;
QSslSocket data;
auto sender = new SharingWindow(&data,false);
sender->root = here;
connectShare(data,owner);
assert(waitFor([&]{return sender->authorized && sender->listId.isEmpty();}));
assert(sender->local.list->topLevelItemCount()==1);
sender->show(); sender->activateWindow();
sender->local.list->setCurrentItem(sender->local.list->topLevelItem(0));
QKeyEvent enterFolder(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);
QApplication::sendEvent(sender->local.list,&enterFolder);
assert(sender->local.path=="目录");
sender->local.back->click();
assert(sender->local.path.isEmpty());
sender->local.list->topLevelItem(0)->setSelected(true);
sender->selected(false,true);
assert(!sender->busy() && sender->selection.size()==1);
sender->remote.list->setFocus();
assert(waitFor([&]{return sender->remote.list->hasFocus();}));
sender->pasteSelection();
assert(waitFor([&]{return sender->streaming;}));
sender->pause->click();
assert(waitFor([&]{return receiver->paused;}));
sender->resume->click();
assert(waitFor([&]{return !sender->busy() && sender->listId.isEmpty();}));
assert(get(there+"/目录/测试.bin")==payload && get(there+"/目录/零.txt").isEmpty());
assert(QDir(there+"/目录/空").exists());
assert(sender->tasks->topLevelItemCount()==4);
sender->clearFinished->click();
assert(sender->tasks->topLevelItemCount()==0);
sender->remote.list->topLevelItem(0)->setSelected(true);
sender->selected(true);
assert(waitFor([&]{return !sender->busy() && sender->listId.isEmpty();}));
assert(get(here+"/目录/测试 (1).bin")==payload);
sender->copyReceived->click();
assert(QApplication::clipboard()->mimeData()->urls().first().toLocalFile()==sender->lastReceived);
sender->enqueue({"目录/测试.bin","取消.bin",here,true,false});
assert(waitFor([&]{return receiver->job && receiver->job->offset>0;}));
sender->pause->click();
assert(waitFor([&]{return receiver->paused;}));
auto answer = [&](QMessageBox::ButtonRole choice) {
    assert(sender->confirmation && sender->confirmation->isVisible());
    assert(sender->confirmation->buttonRole(sender->confirmation->defaultButton())==QMessageBox::RejectRole);
    assert(sender->confirmation->escapeButton()==sender->confirmation->defaultButton());
    for (auto button : sender->confirmation->buttons()) {
        if (sender->confirmation->buttonRole(button)!=choice) continue;
        button->click();
        assert(!sender->confirmation);
        return;
    }
    assert(false);
};
assert(!sender->close());
answer(QMessageBox::RejectRole);
assert(sender->isVisible() && !sender->stopped && sender->busy() && sender->paused);
sender->cancel->click();
answer(QMessageBox::RejectRole);
assert(!sender->stopped && sender->busy() && sender->paused);
sender->cancel->click();
answer(QMessageBox::DestructiveRole);
assert(waitFor([&]{return !receiver->busy() && sender->listId.isEmpty();}));
assert(!QFileInfo::exists(there+"/取消.bin"));
assert(QDir(there).entryList({".ll-part-*"},QDir::Files|QDir::Hidden).isEmpty());
auto clipboard = QApplication::clipboard();
const auto sample = QString("多行🙂\n文本").repeated(12000);
QMimeData sampleText;
sampleText.setText(sample);
clipSender.prepareClip(&sampleText);
assert(waitFor([&]{return clipboard->text()==sample;}));
assert(clipboard->mimeData()->hasFormat("application/x-llremote-origin"));
QImage img(12,14,QImage::Format_ARGB32); img.fill(Qt::cyan);
clipReceiver->prepareClip(clipboard->mimeData());
assert(clipReceiver->clipOut.isEmpty());
QMimeData sampleImage;
sampleImage.setImageData(img);
clipReceiver->prepareClip(&sampleImage);
assert(waitFor([&]{return clipboard->image()==img;}));
assert(!sender->handle({{"op","clip"},{"type","text"},{"size",1}}));
assert(!clipSender.handle({{"op","entries"}}));
server.setSharing(false,true);
assert(waitFor([&]{return clipSender.stopped && !server.peers[0]->clipboard;}));
assert(data.isEncrypted() && !sender->stopped);
server.renewPrivacy(true);
sender->enqueue({"目录/测试.bin","续传.bin",here,true,false});
assert(waitFor([&]{return receiver->job && receiver->job->offset>0;}));
auto saved = receiver->job->offset;
assert(!sender->close() && sender->confirmation);
server.renewPrivacy(false);
assert(waitFor([&]{return sender->stopped && receiver && receiver->stopped;}));
QCoreApplication::sendPostedEvents(nullptr,QEvent::DeferredDelete);
assert(!receiver && !sender->confirmation);
assert(client.isEncrypted() && server.document.strokeCount()==1);
delete sender;
server.renewPrivacy(true);
QSslSocket retry;
sender = new SharingWindow(&retry,false);
sender->root = here;
connectShare(retry,owner);
assert(waitFor([&]{return sender->authorized && sender->listId.isEmpty();}));
sender->enqueue({"目录/测试.bin","续传.bin",here,true,false});
assert(waitFor([&]{return sender->streaming;}));
assert(sender->job->prefix==saved);
assert(waitFor([&]{return !sender->busy();}));
assert(get(there+"/续传.bin")==payload);
{
    FileJob partial;
    assert(partial.openTarget(there,"重传.bin",payload.size(),paired.cert.digest(QCryptographicHash::Sha256)));
    assert(partial.append("different"));
    partial.preserve();
}
sender->enqueue({"目录/测试.bin","重传.bin",here,true,false});
assert(waitFor([&]{return !sender->busy();}));
assert(get(there+"/重传.bin")==payload);
assert(QDir(there).entryList({".ll-part-*"},QDir::Files|QDir::Hidden).isEmpty());
server.renewPrivacy(false);
assert(waitFor([&]{return sender->stopped;}));
QCoreApplication::sendPostedEvents(nullptr,QEvent::DeferredDelete);
delete sender;
fprintf(stdout,"Sharing: copy/paste, interrupted transfer, verified resume and changed-prefix restart passed.\n");
if (argc == 2) {
    // Launch the actual client with a synthetic identity. It must not see the
    // user's configuration or use the Windows desktop clipboard.
    QSettings settings(temporary.filePath("Moonlight Game Streaming Project/Moonlight.ini"),QSettings::IniFormat);
    settings.setValue("certificate",paired.certificate);
    settings.setValue("key",paired.key);
    settings.setValue("uniqueid","1");
    settings.sync();
    assert(settings.status()==QSettings::NoError);
    server.renewPrivacy(true);
    QProcess process;
    auto env = QProcessEnvironment::systemEnvironment();
    env.insert("LLREMOTE_SHARE_CLIENT","1");
    env.insert("LLREMOTE_SHARE_PARENT",QString::number(app.applicationPid()));
    env.insert("LLREMOTE_MOONLIGHT_DATA_DIR",temporary.path());
    QJsonObject config{{"address","127.0.0.1"},{"port",server.serverPort()},{"certificate",encode(serverKeys.cert.toDer())},
        {"session",owner},{"host",host}};
    env.insert("LLREMOTE_SHARE_CONFIG",encode(QJsonDocument(config).toJson()));
    process.setProcessEnvironment(env);
    process.start(app.arguments().at(1),{"--ll-share-client"});
    assert(process.waitForStarted());
    process.write("show\n");
    assert(waitFor([&]{return !receiver.isNull();}));
    assert(receiver->authorized && !receiver->isVisible());
    assert(waitFor([&]{return receiver && receiver->received>0;},4500));
    process.write("close\n");
    assert(waitFor([&]{return process.state()==QProcess::NotRunning;}));
    assert(process.exitCode()==0 && process.exitStatus()==QProcess::NormalExit);
    assert(waitFor([&]{return !server.peers[0]->transfer;}));
    server.renewPrivacy(true);
    server.setSharing(true,true);
    config["clipboard"] = true;
    env.insert("LLREMOTE_SHARE_CONFIG",encode(QJsonDocument(config).toJson()));
    process.setProcessEnvironment(env);
    process.start(app.arguments().at(1),{"--ll-share-client"});
    assert(process.waitForStarted());
    assert(waitFor([&]{return clipReceiver && clipReceiver->authorized && !clipReceiver->isVisible();}));
    server.setSharing(false,true);
    assert(waitFor([&]{return process.state()==QProcess::NotRunning;}));
    assert(process.exitCode()==0 && process.exitStatus()==QProcess::NormalExit);
    fprintf(stdout,"Packaged sharing client: paired helper, heartbeat and supervised exit passed.\n");
}
server.share = {};
fprintf(stdout,"Sharing: session binding, independent channel policy, local locations, TLS upload/download, nested and empty folders, hash, rename, pause, cancel, text, PNG and lease release passed.\n");
