from pathlib import Path
import shutil, subprocess

workspace = Path(__file__).resolve().parents[2]
extension = Path(__file__).resolve().parent
source = workspace / 'third-party' / 'sources' / 'moonlight'
if not (source / 'app' / 'main.cpp').is_file():
    raise SystemExit('Clone the pinned Moonlight v6.2.0 source first.')

def replace(file, old, new):
    path = source / file
    text = path.read_text(encoding='utf-8')
    if new in text:
        return
    if text.count(old) != 1:
        raise SystemExit(f'Pinned source mismatch: {file}')
    path.write_text(text.replace(old, new, 1), encoding='utf-8', newline='\n')

addon = source / 'app' / 'llremote'
addon.mkdir(parents=True, exist_ok=True)
for name in ['llremotebridge.h', 'llremotebridge.cpp', 'llremoteshortcuts.h', 'llremoteinputgate.h', 'llremoteinput.h', 'llannotation.h', 'llannotation.cpp', 'llannotationhost.h', 'llannotationhost.cpp', 'llannotationmodel.h', 'llannotationmodel.cpp', 'llprivacyscreen.h', 'llprivacyscreen.cpp', 'llsharing.h', 'llsharing.cpp', 'lltransfer.h']:
    shutil.copyfile(extension / name, addon / name)
replace('app/app.pro', 'SOURCES += \\\n    backend/nvaddress.cpp', 'SOURCES += llremote/llremotebridge.cpp\nHEADERS += llremote/llremotebridge.h\n\nSOURCES += \\\n    backend/nvaddress.cpp')
replace('app/app.pro', 'QMAKE_LFLAGS += /MANIFEST:embed /MANIFESTINPUT:$${PWD}/Moonlight.exe.manifest', 'QMAKE_LFLAGS += /MANIFEST:embed /MANIFESTINPUT:$$shell_quote($$system_path($$PWD/Moonlight.exe.manifest))')
replace('app/main.cpp', '#include "path.h"', '#include "path.h"\n#include "llremote/llremotebridge.h"')
replace('app/main.cpp', '    SDL_SetMainReady();', '''    bool llSettings = false;
    for (int i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--ll-settings") == 0) {
            llSettings = true;
            for (int n = i; n < argc; ++n) argv[n] = argv[n + 1];
            --argc; --i;
        }
    }
    SDL_SetMainReady();''')
replace('app/main.cpp', '    SDL_SetMainReady();', '''    SDL_SetMainReady();
    if (argc == 2 && strcmp(argv[1], "--ll-audio-outputs") == 0)
        return LLRemoteBridge::listAudioOutputs();''')
replace('app/main.cpp', '    if (QFile(QDir::currentPath() + "/portable.dat").exists()) {', '''    const QString llDataPath = QString::fromUtf8(qgetenv("LLREMOTE_MOONLIGHT_DATA_DIR"));
    if (!llDataPath.isEmpty()) {
        QDir().mkpath(llDataPath);
        QSettings::setDefaultFormat(QSettings::IniFormat);
        QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, llDataPath);
        QSettings::setPath(QSettings::IniFormat, QSettings::SystemScope, llDataPath);
        Path::initialize(true);
    }
    else if (QFile(QDir::currentPath() + "/portable.dat").exists()) {''')
replace('app/main.cpp', '#include <QGuiApplication>', '#include <QGuiApplication>\n#include <QApplication>\n#include "llremote/llsharing.h"')
replace('app/main.cpp', '    QGuiApplication app(argc, argv);', '''    if (qgetenv("LLREMOTE_SHARE_CLIENT") == "1" || qgetenv("LLREMOTE_ANNOTATION_HOST") == "1") {
        QApplication helper(argc, argv);
        if (QCoreApplication::arguments().contains(QStringLiteral("--ll-share-client"))) return LLSharing::runClient();
        if (QCoreApplication::arguments().contains(QStringLiteral("--ll-annotation-host"))) return LLAnnotation::runHost();
        return 2;
    }
    QGuiApplication app(argc, argv);''')
replace('app/main.cpp', '    QGuiApplication app(argc, argv);', '    QGuiApplication app(argc, argv);\n    LLRemoteBridge::start();')
replace('app/main.cpp', '        initialView = "qrc:/gui/PcView.qml";', '        initialView = llSettings ? "qrc:/gui/SettingsView.qml" : "qrc:/gui/PcView.qml";')
replace('app/gui/AutoResizingComboBox.qml', 'ComboBox {\n    property int textWidth', '''ComboBox {
    id: combo
    delegate: ItemDelegate {
        id: row
        readonly property bool current: combo.currentIndex === index
        width: ListView.view.width
        leftPadding: 12
        rightPadding: 32
        text: model[combo.textRole]
        font.bold: current
        hoverEnabled: combo.hoverEnabled
        highlighted: combo.highlightedIndex === index
        background: Rectangle {
            implicitHeight: 36
            color: row.current ? "#2456a6" : row.highlighted ? "#595959" : "transparent"
        }
        Image {
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            visible: row.current
            width: 16
            height: 16
            source: "qrc:/qt-project.org/imports/QtQuick/Controls/Material/images/check.png"
        }
    }

    property int textWidth''')
replace('app/main.cpp', '    bool hasGUI = true;', '    bool hasGUI = true;\n    ComputerManager* llCliManager = nullptr;')
pair_context = '''            auto launcher = new CliPair::Launcher(pairParser.getHost(), pairParser.getPredefinedPin(), &app);
            engine.rootContext()->setContextProperty("launcher", launcher);
            break;'''
managed_pair = '''            auto launcher = new CliPair::Launcher(pairParser.getHost(), pairParser.getPredefinedPin(), &app);
            engine.rootContext()->setContextProperty("launcher", launcher);
            if (qgetenv("LLREMOTE_HEADLESS_PAIR") == "1") {
                hasGUI = false;
                QObject::connect(launcher, &CliPair::Launcher::success, &app, [] { QCoreApplication::exit(0); }, Qt::QueuedConnection);
                QObject::connect(launcher, &CliPair::Launcher::failed, &app, [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
                llCliManager = new ComputerManager(StreamingPreferences::get());
                launcher->execute(llCliManager);
            }
            break;'''
legacy_pair = managed_pair.replace('                llCliManager = new ComputerManager(StreamingPreferences::get());\n                launcher->execute(llCliManager);', '                launcher->execute(new ComputerManager(StreamingPreferences::get()));')
main_path = source / 'app/main.cpp'
main_text = main_path.read_text(encoding='utf-8')
if legacy_pair in main_text:
    main_path.write_text(main_text.replace(legacy_pair, managed_pair, 1), encoding='utf-8', newline='\n')
replace('app/main.cpp', pair_context, managed_pair)
replace('app/main.cpp', '            auto launcher = new CliListApps::Launcher(listParser.getHost(), listParser, &app);\n            launcher->execute(new ComputerManager(StreamingPreferences::get()));', '            auto launcher = new CliListApps::Launcher(listParser.getHost(), listParser, &app);\n            llCliManager = new ComputerManager(StreamingPreferences::get());\n            launcher->execute(llCliManager);')
replace('app/main.cpp', '    QThreadPool::globalInstance()->waitForDone(30000);', '    QThreadPool::globalInstance()->waitForDone(30000);\n    // Flush the pairing certificate before the CLI process exits.\n    delete llCliManager;\n    llCliManager = nullptr;')
replace('app/backend/computerseeker.cpp', '#include <QTimer>', '#include <QTimer>\n#include <QHostAddress>\n#include <QUrl>')
replace('app/backend/computerseeker.cpp', '    if (!findMatchingComputer()) {', '''    if (qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS")) {
        // Refresh the current address and reuse certificates by Sunshine UUID.
        // Polling saved addresses can otherwise choose a stale route or a namesake.
        m_ComputerManager->addNewHostManually(m_ComputerName);
        return;
    }
    if (!findMatchingComputer()) {''')
replace('app/backend/computerseeker.cpp', '    QString value = m_ComputerName.toLower();', '''    if (qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS")) {
        const QUrl target = QUrl::fromUserInput("moonlight://" + m_ComputerName);
        const QString expectedUuid = qEnvironmentVariable("LLREMOTE_TARGET_UUID");
        const auto active = computer->activeAddress;
        const auto matchesAddress = [&](const QString& host, int port) {
            if (active.port() != port) return false;
            const QHostAddress ip(host);
            return ip.isNull() ? active.address().compare(host, Qt::CaseInsensitive) == 0
                               : QHostAddress(active.address()) == ip;
        };
        if (!expectedUuid.isEmpty() && computer->uuid.compare(expectedUuid, Qt::CaseInsensitive) != 0)
            return false;
        if (QHostAddress(m_ComputerName).protocol() == QAbstractSocket::IPv6Protocol)
            return matchesAddress(m_ComputerName, DEFAULT_HTTP_PORT);
        return target.isValid() && !target.host().isEmpty()
            && matchesAddress(target.host(), target.port(DEFAULT_HTTP_PORT));
    }

    QString value = m_ComputerName.toLower();''')
replace('app/backend/computerseeker.cpp', '#include "computermanager.h"', '#include "computermanager.h"\n#include "nvhttp.h"')
replace('app/backend/computerseeker.cpp', '    NvComputer* matchingComputer = findMatchingComputer();', '    NvComputer* matchingComputer = qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS") ? nullptr : findMatchingComputer();')
replace('app/backend/computerseeker.cpp', '        m_ComputerManager->stopPollingAsync();\n        m_TimeoutTimer->stop();', '''        if (!qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS")) {
            m_ComputerManager->stopPollingAsync();
        }
        m_TimeoutTimer->stop();''')
replace('app/backend/computerseeker.cpp', '    m_TimeoutTimer->stop();\n    m_ComputerManager->stopPollingAsync();\n    emit errorTimeout();', '''    m_TimeoutTimer->stop();
    if (!qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS")) {
        m_ComputerManager->stopPollingAsync();
    }
    emit errorTimeout();''')
replace('app/backend/computermanager.cpp', '        NvComputer* newComputer = new NvComputer(http, serverInfo);', '''        NvComputer* newComputer = new NvComputer(http, serverInfo);
        const bool exactAddress = !m_Mdns && qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS");
        const QString expectedUuid = qEnvironmentVariable("LLREMOTE_TARGET_UUID");
        if (exactAddress && !expectedUuid.isEmpty() && newComputer->uuid.compare(expectedUuid, Qt::CaseInsensitive) != 0) {
            delete newComputer;
            emit computerAddCompleted(false, false);
            return;
        }''')
replace('app/backend/computermanager.cpp', '                if (changed) {\n                    qInfo() << existingComputer->name', '                if (changed || exactAddress) {\n                    qInfo() << existingComputer->name')
replace('app/backend/computermanager.cpp', '                if (!m_Mdns && addressIsSiteLocalV4 && newComputer->getActiveAddressReachability() != NvComputer::RI_VPN) {', '                if (!m_Mdns && !exactAddress && addressIsSiteLocalV4 && newComputer->getActiveAddressReachability() != NvComputer::RI_VPN) {')
replace('app/backend/computermanager.cpp', '                if (m_ComputerManager->m_Prefs->detectNetworkBlocking) {', '                if (!qEnvironmentVariableIsSet("LLREMOTE_EXACT_ADDRESS") && m_ComputerManager->m_Prefs->detectNetworkBlocking) {')
replace('app/backend/computermanager.cpp', '            NvComputer httpsComputer(http, serverInfo);\n            newComputer->update(httpsComputer);', '''            NvComputer httpsComputer(http, serverInfo);
            if (exactAddress && httpsComputer.uuid != newComputer->uuid) {
                delete newComputer;
                emit computerAddCompleted(false, false);
                return;
            }
            newComputer->update(httpsComputer);''')
replace('app/backend/computermanager.cpp', '        // Update addresses depending on the context', '''        if (exactAddress && qgetenv("LLREMOTE_EXACT_ADDRESS") == "stream" &&
            newComputer->pairState == NvComputer::PS_PAIRED) {
            // Streaming normally receives an app list from the polling thread.
            // Fetch it from the verified address before notifying the launcher.
            try {
                newComputer->appList = http.getAppList();
            } catch (const std::exception&) {
                delete newComputer;
                emit computerAddCompleted(false, false);
                return;
            }
        }

        // Update addresses depending on the context''')
replace('app/main.cpp', 'commandLineParserResult == GlobalCommandLineParser::NormalStartRequested);', 'commandLineParserResult == GlobalCommandLineParser::NormalStartRequested && !llSettings);')
replace('app/main.cpp', '        if (engine.rootObjects().isEmpty())\n            return -1;', '        if (engine.rootObjects().isEmpty())\n            return -1;\n        LLRemoteBridge::setSettingsVisible(llSettings);')
replace('app/path.cpp', '        s_LogDir = QDir::currentPath();', '        const QString llBase = qgetenv("LLREMOTE_MOONLIGHT_DATA_DIR").isEmpty() ? QDir::currentPath() : QString::fromUtf8(qgetenv("LLREMOTE_MOONLIGHT_DATA_DIR"));\n        s_LogDir = llBase;')
for leaf in ['boxart', 'qmlcache', 'cache']:
    replace('app/path.cpp', f'QDir::currentPath() + "/{leaf}"', f'llBase + "/{leaf}"')
replace('app/streaming/session.cpp', '#include "session.h"', '#include "session.h"\n#include "../llremote/llremotebridge.h"\n#include <QJsonObject>\n#include <memory>')
replace('app/streaming/session.cpp', '    emit connectionStarted();', '    LLRemoteBridge::setConnected(true);\n    emit connectionStarted();')
event_start = '        case SDL_USEREVENT:\n            switch (event.user.code) {'
old_event = event_start + '''
            case LLRemoteBridge::EventCode: {
                std::unique_ptr<QJsonObject> request(static_cast<QJsonObject*>(event.user.data1));
                llRemoteRequest(*request);
                break;
            }'''
new_event = event_start + '''
            case LLRemoteBridge::EventCode:
                LLRemoteBridge::processRequest([this](const QJsonObject& request) {
                    return llRemoteRequest(request);
                });
                if (m_ShouldExit) goto DispatchDeferredCleanup;
                break;'''
session_source = source / 'app/streaming/session.cpp'
replace('app/streaming/session.cpp', 'void Session::getWindowDimensions(int& x, int& y,', '''static SDL_Rect llWindowSize(const QByteArray& aspect, int streamWidth, int streamHeight, int maxWidth, int maxHeight);

void Session::getWindowDimensions(int& x, int& y,''')
replace('app/streaming/session.cpp', '    x = y = SDL_WINDOWPOS_CENTERED_DISPLAY(displayIndex);', '''    const auto windowAspect = qgetenv("LLREMOTE_WINDOW_ASPECT");
    if (!m_IsFullScreen && !windowAspect.isEmpty() && windowAspect != "stream" &&
        SDL_GetDisplayUsableBounds(displayIndex, &usableBounds) == 0) {
        const auto size = llWindowSize(windowAspect, m_StreamConfig.width, m_StreamConfig.height,
                                      usableBounds.w * 9 / 10, qMin(height, usableBounds.h * 9 / 10));
        width = size.w;
        height = size.h;
    }
    x = y = SDL_WINDOWPOS_CENTERED_DISPLAY(displayIndex);''')
session_text = session_source.read_text(encoding='utf-8')
if old_event in session_text:
    session_source.write_text(session_text.replace(old_event, new_event, 1), encoding='utf-8', newline='\n')
replace('app/streaming/session.cpp', event_start, new_event)
replace('app/streaming/session.cpp', '    m_InputHandler->setCaptureActive(false);', '    LLRemoteBridge::setConnected(false);\n    m_InputHandler->setCaptureActive(false);')
header = source / 'app/streaming/session.h'
header_text = header.read_text(encoding='utf-8')
old_declaration = '    void llRemoteRequest(const QJsonObject& request);\n'
if old_declaration in header_text:
    header.write_text(header_text.replace(old_declaration, '', 1), encoding='utf-8', newline='\n')
replace('app/streaming/session.h', '    void exec();', '    bool llRemoteRequest(const QJsonObject& request);\n    bool setFullscreenMode(Uint32 mode);\n    void exec();')
replace('app/streaming/session.h', 'class Session : public QObject', 'class QJsonObject;\n\nclass Session : public QObject')
replace('app/streaming/session.cpp', '''    bool fullScreen = !(SDL_GetWindowFlags(m_Window) & m_FullScreenFlag);
''', '''    const bool fullScreen = (SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN) != 0;
    setFullscreenMode(fullScreen ? 0 : m_FullScreenFlag);
}

bool Session::setFullscreenMode(Uint32 mode)
{
    const auto current = SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN_DESKTOP;
    if (current == mode) return true;

    int oldWidth, oldHeight;
    SDL_GetWindowSize(m_Window, &oldWidth, &oldHeight);
''')
replace('app/streaming/session.cpp', '    SDL_SetWindowFullscreen(m_Window, fullScreen ? m_FullScreenFlag : 0);', '''    const bool applied = SDL_SetWindowFullscreen(m_Window, mode) == 0;
    if (!applied) {
        SDL_LogWarn(SDL_LOG_CATEGORY_APPLICATION, "Failed to change window mode: %s", SDL_GetError());
    }''')
replace('app/streaming/session.cpp', '    if (!fullScreen && m_FullScreenFlag == SDL_WINDOW_FULLSCREEN) {', '    if (applied && mode == 0 && current == SDL_WINDOW_FULLSCREEN) {')
replace('app/streaming/session.cpp', '''    m_InputHandler->updatePointerRegionLock();
}

void Session::notifyMouseEmulationMode''', '''    m_InputHandler->updatePointerRegionLock();

    // Even a same-size mode change needs a replacement decoder after the reset above.
    int width, height;
    SDL_GetWindowSize(m_Window, &width, &height);
    if (width == oldWidth && height == oldHeight) {
        SDL_Event resize{};
        resize.type = SDL_WINDOWEVENT;
        resize.window.windowID = SDL_GetWindowID(m_Window);
        resize.window.event = SDL_WINDOWEVENT_SIZE_CHANGED;
        resize.window.data1 = width;
        resize.window.data2 = height;
        SDL_PushEvent(&resize);
    }
    return applied;
}

void Session::notifyMouseEmulationMode''')
replace('app/streaming/session.cpp', '    Uint32 defaultWindowFlags = SDL_WINDOW_ALLOW_HIGHDPI | SDL_WINDOW_RESIZABLE;', '''    if (!qgetenv("LLREMOTE_PIPE_NAME").isEmpty()) {
        SDL_SetHint(SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS, "0");
    }
    Uint32 defaultWindowFlags = SDL_WINDOW_ALLOW_HIGHDPI | SDL_WINDOW_RESIZABLE;''')
text = session_source.read_text(encoding='utf-8')
for declaration in ('\nvoid Session::llRemoteRequest(', '\nbool Session::llRemoteRequest('):
    if declaration in text:
        text = text.split(declaration, 1)[0].rstrip() + '\n'
session_source.write_text(text + '\n' + (extension / 'session-management.cpp.inc').read_text(encoding='utf-8'), encoding='utf-8', newline='\n')
replace('app/streaming/session.cpp', '    // Input handler might need to start/stop keyboard grab after changing modes', '''    if (applied && mode == 0 && !qgetenv("LLREMOTE_PIPE_NAME").isEmpty()) {
        m_InputHandler->raiseAllKeys();
        m_InputHandler->setCaptureActive(false);
        SDL_SetWindowBordered(m_Window, SDL_TRUE);
        SDL_SetWindowResizable(m_Window, SDL_TRUE);
    }

    // Input handler might need to start/stop keyboard grab after changing modes''')
replace('app/streaming/input/input.cpp', '    if (!(SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN) && !m_AbsoluteMouseMode) {', '''    if (!(SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN) &&
        (!m_AbsoluteMouseMode || !qgetenv("LLREMOTE_PIPE_NAME").isEmpty())) {
        SDL_CaptureMouse(SDL_FALSE);
        m_PendingMouseButtonsAllUpOnVideoRegionLeave = false;''')
replace('app/streaming/input/input.cpp', '''        if (m_AbsoluteMouseMode || SDL_SetRelativeMouseMode(SDL_TRUE) < 0) {
            // Relative mouse mode didn't work or was disabled, so we'll just hide the cursor
            SDL_ShowCursor(m_MouseCursorCapturedVisibilityState);''', '''        const bool desktopWindow = !qgetenv("LLREMOTE_PIPE_NAME").isEmpty() &&
                                   !(SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN);
        if (m_AbsoluteMouseMode || desktopWindow || SDL_SetRelativeMouseMode(SDL_TRUE) < 0) {
            // In a desktop window, send relative deltas without trapping the local pointer.
            SDL_ShowCursor(desktopWindow && !m_AbsoluteMouseMode
                           ? SDL_ENABLE : m_MouseCursorCapturedVisibilityState);''')
replace('app/streaming/input/mouse.cpp', '    if (isCaptureActive() && m_PointerRegionLockActive) {', '''    const bool desktopWindow = !qgetenv("LLREMOTE_PIPE_NAME").isEmpty() &&
                               !(SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN);
    if (isCaptureActive() && m_PointerRegionLockActive && !desktopWindow) {''')
replace('app/streaming/input/input.h', '    void setCaptureActive(bool active);', '''    void setCaptureActive(bool active);
    void llRemoteSetMouseMode(bool absolute) {
        const bool captured = isCaptureActive();
        setCaptureActive(false);
        m_AbsoluteMouseMode = absolute;
        if (captured) setCaptureActive(true);
        updatePointerRegionLock();
    }''')
replace('app/streaming/input/input.h', '#include "SDL_compat.h"', '#include "SDL_compat.h"\n\nclass QJsonObject;')
replace('app/streaming/input/input.h', '    bool isCaptureActive();', '    bool isCaptureActive();\n    void llRemoteSetShortcuts(const QJsonObject& shortcuts);')
input_header = 'app/streaming/input/input.h'
replace(input_header, 'class QJsonObject;', 'class QJsonObject;\n#include "../../llremote/llremoteshortcuts.h"')
# Upgrade an already patched checkout as well as a clean v6.2.0 checkout.
old_bindings = '''    struct LlRemoteShortcut {
        SDL_Keycode key;
        Uint16 modifiers;
    } m_LlRemoteShortcuts[3]{};
    SDL_Scancode m_LlRemoteShortcutRelease = SDL_SCANCODE_UNKNOWN;'''
if old_bindings in (source / input_header).read_text(encoding='utf-8'):
    replace(input_header, old_bindings, '    LLRemoteShortcuts m_LlRemoteShortcuts;')
replace(input_header, '    void performSpecialKeyCombo(KeyCombo combo);', '''    bool llRemoteHandleShortcut(const SDL_KeyboardEvent* event);
    LLRemoteShortcuts m_LlRemoteShortcuts;
    void performSpecialKeyCombo(KeyCombo combo);''')
replace('app/streaming/input/input.cpp', '#include <QGuiApplication>', '#include <QGuiApplication>\n#include <QJsonDocument>\n#include <QJsonObject>')
replace('app/streaming/input/input.cpp', '    m_SpecialKeyCombos[KeyComboToggleKeyboardGrab].enabled = WMUtils::isRunningDesktopEnvironment();', '''    m_SpecialKeyCombos[KeyComboToggleKeyboardGrab].enabled = WMUtils::isRunningDesktopEnvironment();
    if (qEnvironmentVariableIsSet("LLREMOTE_SHORTCUTS")) {
        llRemoteSetShortcuts(QJsonDocument::fromJson(qgetenv("LLREMOTE_SHORTCUTS")).object());
    }''')
keyboard = source / 'app/streaming/input/keyboard.cpp'
keyboard_text = keyboard.read_text(encoding='utf-8')
keyboard_headers = ('#include "../../llremote/llremoteinput.h"\n', '#include <QJsonObject>\n', '#include <cstdio>\n')
before, marker, rest = keyboard_text.partition('#include "SDL_compat.h"\n')
if not marker:
    raise SystemExit('Pinned source mismatch: app/streaming/input/keyboard.cpp')
# Older applications of the shortcut and viewing patches can repeat these includes.
while rest.startswith(keyboard_headers):
    rest = rest.split('\n', 1)[1]
entry = 'void SdlInputHandler::handleKeyEvent(SDL_KeyboardEvent* event)'
before_handler, handler, after_handler = rest.partition(entry)
if not handler:
    raise SystemExit('Pinned source mismatch: keyboard event handler')
before_handler = before_handler.split('void SdlInputHandler::llRemoteSetShortcuts(', 1)[0]
# Normalize older patches that checked the same shortcut twice.
after_handler = after_handler.replace('    if (llRemoteHandleShortcut(event)) return;\n', '')
after_handler = after_handler.replace('    if (LLRemoteInput::watching.load()) return;\n', '')
check = '    // Check for our special key combos'
prefix, special, tail = after_handler.partition(check)
if not special:
    raise SystemExit('Pinned source mismatch: keyboard shortcut dispatch')
shortcut_handler = r'''void SdlInputHandler::llRemoteSetShortcuts(const QJsonObject& shortcuts)
{
    m_LlRemoteShortcuts.set(shortcuts);
    m_SpecialKeyCombos[KeyComboUngrabInput].enabled = false;
    m_SpecialKeyCombos[KeyComboToggleMinimize].enabled = false;
    m_SpecialKeyCombos[KeyComboTogglePointerRegionLock].enabled = false;
}

bool SdlInputHandler::llRemoteHandleShortcut(const SDL_KeyboardEvent* event)
{
    QByteArray action;
    if (!m_LlRemoteShortcuts.consume(*event, action)) return false;
    if (action.isEmpty()) return true;
    if (action == "mouse") {
        if (!LLRemoteInput::watching.load()) performSpecialKeyCombo(KeyComboUngrabInput);
    } else {
        raiseAllKeys();
        fprintf(stdout, "LLREMOTE_SHORTCUT %s\n", action.constData());
        fflush(stdout);
    }
    return true;
}

'''
updated_keyboard = (before + marker + ''.join(keyboard_headers) + before_handler +
                    shortcut_handler + handler + prefix.rstrip() +
                    '\n\n    if (llRemoteHandleShortcut(event)) return;\n    if (LLRemoteInput::watching.load()) return;\n\n' +
                    special + tail)
if updated_keyboard != keyboard_text:
    keyboard.write_text(updated_keyboard, encoding='utf-8', newline='\n')
replace('app/streaming/video/ffmpeg.cpp', '#include "ffmpeg.h"', '#include "ffmpeg.h"\n#include "../../llremote/llremotebridge.h"')
replace('app/streaming/video/ffmpeg.cpp', '#include "utils.h"', '#include "utils.h"\n#include "../../llremote/llannotation.h"')
replace('app/streaming/video/ffmpeg.cpp', '    if (du->frameHostProcessingLatency != 0) {', '    if (du->frameHostProcessingLatency != 0) {\n        LLAnnotation::frameCaptured();')
pacer = 'app/streaming/video/ffmpeg-renderers/pacer/pacer.cpp'
replace(pacer, '#include "pacer.h"', '#include "pacer.h"\n#include "llremote/llannotation.h"')
replace(pacer, '    m_VideoStats->renderedFrames++;', '    m_VideoStats->renderedFrames++;\n    LLAnnotation::frameRendered();')
mouse = 'app/streaming/input/mouse.cpp'
replace(mouse, '#include "input.h"', '#include "input.h"\n#include "../../llremote/llannotation.h"')
for call in ['            LiSendMousePositionEvent((short)x, (short)y, dst.w, dst.h);', '        LiSendMouseMoveEvent(xrel, yrel);']:
    replace(mouse, call, call + '\n' + call[:len(call) - len(call.lstrip())] + 'LLAnnotation::mouseMoved();')
replace('app/streaming/video/ffmpeg.cpp', '            LLRemoteBridge::publishMetrics(lastTwoWndStats);', '            LLRemoteBridge::publishMetrics(lastTwoWndStats, m_BwTracker.GetAverageMbps());')
replace('app/streaming/video/ffmpeg.cpp', '        if (Session::get()->getOverlayManager().isOverlayEnabled(Overlay::OverlayDebug)) {', '        if (Session::get()->getOverlayManager().isOverlayEnabled(Overlay::OverlayDebug) || !qgetenv("LLREMOTE_PIPE_NAME").isEmpty()) {')
replace('app/streaming/video/ffmpeg.cpp', '            stringifyVideoStats(lastTwoWndStats,', '            LLRemoteBridge::publishMetrics(lastTwoWndStats, m_BwTracker.GetAverageMbps());\n            stringifyVideoStats(lastTwoWndStats,')
audio_renderer = 'app/streaming/audio/renderers/sdlaud.cpp'
replace(audio_renderer, '#include "sdl.h"', '#include "sdl.h"\n#include <QByteArray>')
replace(audio_renderer, '#include <QByteArray>', '#include <QByteArray>\n#include <QString>')
old_audio_device = '    const auto llDevice = qgetenv("LLREMOTE_AUDIO_DEVICE");'
audio_device = '    const auto llDevice = qEnvironmentVariable("LLREMOTE_AUDIO_DEVICE").toUtf8();'
if old_audio_device in (source / audio_renderer).read_text(encoding='utf-8'):
    replace(audio_renderer, old_audio_device, audio_device)
replace(audio_renderer, '    m_AudioDevice = SDL_OpenAudioDevice(NULL, 0, &want, &have, 0);', audio_device + '\n    m_AudioDevice = SDL_OpenAudioDevice(llDevice.isEmpty() ? NULL : llDevice.constData(), 0, &want, &have, 0);')
# Viewing mode blocks at both event dispatch and the final input sender. The
# sender guard also covers SDL timer threads that don't use session dispatch.
for leaf in ['input.cpp', 'mouse.cpp', 'gamepad.cpp', 'abstouch.cpp', 'reltouch.cpp']:
    replace(f'app/streaming/input/{leaf}', '#include "SDL_compat.h"', '#include "SDL_compat.h"\n#include "../../llremote/llremoteinput.h"')
replace('app/streaming/input/input.h', '    void llRemoteSetShortcuts(const QJsonObject& shortcuts);', '    void llRemoteSetShortcuts(const QJsonObject& shortcuts);\n    void llRemoteSetViewing(bool enabled);')
replace('app/streaming/input/input.cpp', 'void SdlInputHandler::setCaptureActive(bool active)\n{', 'void SdlInputHandler::setCaptureActive(bool active)\n{\n    if (LLRemoteInput::watching.load()) active = false;')
for file, signatures in {
    'mouse.cpp': ['handleMouseButtonEvent(SDL_MouseButtonEvent* event)', 'handleMouseMotionEvent(SDL_MouseMotionEvent* event)', 'handleMouseWheelEvent(SDL_MouseWheelEvent* event)', 'notifyMouseLeave()'],
    'input.cpp': ['handleTouchFingerEvent(SDL_TouchFingerEvent* event)'],
    'gamepad.cpp': ['handleControllerAxisEvent(SDL_ControllerAxisEvent* event)', 'handleControllerButtonEvent(SDL_ControllerButtonEvent* event)', 'handleControllerSensorEvent(SDL_ControllerSensorEvent* event)', 'handleControllerTouchpadEvent(SDL_ControllerTouchpadEvent* event)'],
}.items():
    for signature in signatures:
        declaration = f'void SdlInputHandler::{signature}\n{{'
        replace(f'app/streaming/input/{file}', declaration, declaration + '\n    if (LLRemoteInput::watching.load()) return;')
input_source = source / 'app/streaming/input/input.cpp'
input_text = input_source.read_text(encoding='utf-8')
if '\nvoid SdlInputHandler::llRemoteSetViewing(' in input_text:
    input_text = input_text.split('\nvoid SdlInputHandler::llRemoteSetViewing(', 1)[0].rstrip() + '\n'
input_source.write_text(input_text + '\n' + (extension / 'input-viewing.cpp.inc').read_text(encoding='utf-8'), encoding='utf-8', newline='\n')

project_path = source / 'app/app.pro'
project_text = project_path.read_text(encoding='utf-8')
project_marker = '\n# LLRemote shared annotation sources\n'
project_text = project_text.split(project_marker, 1)[0].rstrip() + '\n'
project_path.write_text(project_text + project_marker + 'QT += widgets\nSOURCES += llremote/llsharing.cpp llremote/llannotation.cpp llremote/llannotationhost.cpp llremote/llannotationmodel.cpp llremote/llprivacyscreen.cpp\nHEADERS += llremote/llannotation.h llremote/llannotationhost.h llremote/llannotationmodel.h llremote/llremoteinput.h llremote/llremoteinputgate.h llremote/llprivacyscreen.h\n', encoding='utf-8', newline='\n')
replace('app/main.cpp', '#include "llremote/llremotebridge.h"', '#include "llremote/llremotebridge.h"\n#include "llremote/llannotationhost.h"')
replace('app/main.cpp', '    LLRemoteBridge::start();', '    LLRemoteBridge::start();\n    if (QCoreApplication::arguments().contains(QStringLiteral("--ll-annotation-host"))) return LLAnnotation::runHost();')
replace('app/streaming/session.cpp', '#include <memory>', '#include <memory>\n#include "../llremote/llannotation.h"')
replace('app/languages/qml_zh_CN.ts', '<translation>流式传输启动时将目标计算机的扬声器静音</translation>', '<translation>被控端静音运行</translation>')
old_start = '    LLAnnotation::startSession(m_Computer, m_Window, m_StreamConfig.width, m_StreamConfig.height);'
new_start = '    LLAnnotation::startSession(m_Computer, m_Window, m_StreamConfig.width, m_StreamConfig.height, m_Preferences->playAudioOnHost);'
if old_start in (source / 'app/streaming/session.cpp').read_text(encoding='utf-8'):
    replace('app/streaming/session.cpp', old_start, new_start)
replace('app/streaming/session.cpp', '    m_InputHandler->setWindow(m_Window);', '    m_InputHandler->setWindow(m_Window);\n' + new_start)
replace('app/streaming/session.cpp', '    QString rtspSessionUrl;\n\n    try {\n        NvHTTP http(m_Computer);', '    QString rtspSessionUrl;\n\n    LLAnnotation::prepareHostDisplay(m_Computer);\n    try {\n        NvHTTP http(m_Computer);')
replace('app/main.cpp', '    return err;\n}', '''    const int launchFailure = LLRemoteBridge::launchFailure.load();
    return launchFailure ? launchFailure : err;
}''')
replace('app/streaming/session.cpp', '''    } catch (const GfeHttpResponseException& e) {
        emit displayLaunchError(tr("Host returned error: %1").arg(e.toQString()));''', '''    } catch (const GfeHttpResponseException& e) {
        if (LLRemoteBridge::reportLaunchFailure(e.getStatusCode())) return false;
        emit displayLaunchError(tr("Host returned error: %1").arg(e.toQString()));''')
replace('app/streaming/session.cpp', '''    } catch (const QtNetworkReplyException& e) {
        emit displayLaunchError(e.toQString());''', '''    } catch (const QtNetworkReplyException& e) {
        if (e.getError() == QNetworkReply::TimeoutError && LLRemoteBridge::reportLaunchFailure(408)) return false;
        if (e.getError() == QNetworkReply::ServiceUnavailableError && LLRemoteBridge::reportLaunchFailure(503)) return false;
        emit displayLaunchError(e.toQString());''')
replace('app/streaming/session.cpp', '    LLRemoteBridge::setConnected(false);', '    LLAnnotation::stopSession();\n    LLRemoteBridge::setConnected(false);')
replace('app/streaming/session.cpp', '        switch (event.type) {', '        if (LLAnnotation::handleEvent(event, m_Window, m_OverlayManager)) continue;\n        switch (event.type) {')
replace('app/streaming/video/overlaymanager.h', '    OverlayStatusUpdate,', '    OverlayStatusUpdate,\n    OverlayAnnotation,')
replace('app/streaming/video/overlaymanager.h', '    OverlayAnnotation,', '    OverlayAnnotation,\n    OverlayPerformance,')
replace('app/streaming/session.cpp', '        if (LLAnnotation::handleEvent(event, m_Window, m_OverlayManager)) continue;', '''        if (event.type == SDL_USEREVENT && event.user.code == LLRemoteBridge::PerformanceEvent) {
            LLRemoteBridge::refreshPerformance(m_Window, m_OverlayManager);
            continue;
        }
        if (LLAnnotation::handleEvent(event, m_Window, m_OverlayManager)) continue;''')
replace('app/streaming/session.cpp', '        if (event.type == SDL_USEREVENT && event.user.code == LLRemoteBridge::PerformanceEvent) {', '''        if (event.type == SDL_USEREVENT && event.user.code == LLAnnotation::VideoEvent) {
            const auto action = LLAnnotation::takeVideoAction(event.user.windowID);
            if (action == LLAnnotation::VideoAction::None || !m_VideoDecoder) continue;
            if (action == LLAnnotation::VideoAction::Keyframe || (SDL_GetWindowFlags(m_Window) & SDL_WINDOW_MINIMIZED)) {
                LiRequestIdrFrame();
                continue;
            }
            // Use the native session reset path, including the IDR and pointer lock update.
            event.type = SDL_RENDER_DEVICE_RESET;
        }
        if (event.type == SDL_USEREVENT && event.user.code == LLRemoteBridge::PerformanceEvent) {''')
replace('app/streaming/video/overlaymanager.h', '    void setOverlayRenderer(IOverlayRenderer* renderer);', '    void setOverlayRenderer(IOverlayRenderer* renderer);\n    void setOverlayPixels(OverlayType type, SDL_Surface* surface);')
replace('app/streaming/video/overlaymanager.cpp', '#include "overlaymanager.h"', '#include "overlaymanager.h"\n#include "../../llremote/llannotation.h"')
replace('app/streaming/video/overlaymanager.cpp', '    m_Renderer = renderer;', '    m_Renderer = renderer;\n    if (renderer) LLAnnotation::redraw();')
overlay_path = source / 'app/streaming/video/overlaymanager.cpp'
overlay_text = overlay_path.read_text(encoding='utf-8')
overlay_marker = '\nvoid OverlayManager::setOverlayPixels('
overlay_text = overlay_text.split(overlay_marker, 1)[0].rstrip() + '\n'
overlay_path.write_text(overlay_text + '''
void OverlayManager::setOverlayPixels(OverlayType type, SDL_Surface* surface)
{
    m_Overlays[type].enabled = surface != nullptr;
    auto old = static_cast<SDL_Surface*>(SDL_AtomicSetPtr(reinterpret_cast<void**>(&m_Overlays[type].surface), surface));
    if (m_Renderer) m_Renderer->notifyOverlayUpdated(type);
    if (old) SDL_FreeSurface(old);
}
''', encoding='utf-8', newline='\n')
for renderer in ['d3d11va.cpp', 'dxva2.cpp', 'sdlvid.cpp']:
    file = f'app/streaming/video/ffmpeg-renderers/{renderer}'
    # Each Windows renderer keeps its native acceleration and applies the same
    # clipped source/destination geometry, without changing the host resolution.
    first_include = '#include "' + renderer.replace('.cpp', '.h') + '"'
    replace(file, first_include, first_include + '\n#include "../../../llremote/llannotation.h"')
    dimensions = 'SDL_GetRendererOutputSize(m_Renderer, &dst.w, &dst.h);' if renderer == 'sdlvid.cpp' else 'dst.h = m_DisplayHeight;'
    context = dimensions + '\n' + ('\n' if renderer == 'dxva2.cpp' else '') + '    ' + ('    ' if renderer == 'd3d11va.cpp' else '') + 'StreamUtils::scaleSourceToDestinationSurface(&src, &dst);'
    # The D3D11 code sits one indentation level deeper.
    if renderer == 'd3d11va.cpp': context = 'dst.h = m_DisplayHeight;\n        StreamUtils::scaleSourceToDestinationSurface(&src, &dst);'
    indent = '        ' if renderer == 'd3d11va.cpp' else '    '
    window_size = 'dst.w, dst.h' if renderer == 'sdlvid.cpp' else 'm_DisplayWidth, m_DisplayHeight'
    if renderer == 'sdlvid.cpp':
        replace(file, context, context + '\n    int llWidth, llHeight; SDL_GetRendererOutputSize(m_Renderer, &llWidth, &llHeight);\n    LLAnnotation::transformVideoRects(&src, &dst, llWidth, llHeight);')
    else: replace(file, context, context + '\n' + indent + f'LLAnnotation::transformVideoRects(&src, &dst, {window_size});')
replace('app/streaming/video/ffmpeg-renderers/d3d11va.h', '    Microsoft::WRL::ComPtr<ID3D11Buffer> m_VideoVertexBuffer;', '    Microsoft::WRL::ComPtr<ID3D11Buffer> m_VideoVertexBuffer;\n    uint64_t m_LlViewRevision = 0;')
replace('app/streaming/video/ffmpeg-renderers/d3d11va.cpp', '    if (frameChanged || !m_VideoVertexBuffer) {', '    if (frameChanged || !m_VideoVertexBuffer || m_LlViewRevision != LLAnnotation::viewRevision()) {\n        m_LlViewRevision = LLAnnotation::viewRevision();')
replace('app/streaming/video/ffmpeg-renderers/d3d11va.cpp', '        float uMax = (float)frame->width / framesContext->width;\n        float vMax = (float)frame->height / framesContext->height;', '        float uMin = (float)src.x / framesContext->width;\n        float vMin = (float)src.y / framesContext->height;\n        float uMax = (float)(src.x + src.w) / framesContext->width;\n        float vMax = (float)(src.y + src.h) / framesContext->height;')
replace('app/streaming/video/ffmpeg-renderers/d3d11va.cpp', '''            {renderRect.x, renderRect.y, 0, vMax},
            {renderRect.x, renderRect.y+renderRect.h, 0, 0},
            {renderRect.x+renderRect.w, renderRect.y, uMax, vMax},
            {renderRect.x+renderRect.w, renderRect.y+renderRect.h, uMax, 0},''', '''            {renderRect.x, renderRect.y, uMin, vMax},
            {renderRect.x, renderRect.y+renderRect.h, uMin, vMin},
            {renderRect.x+renderRect.w, renderRect.y, uMax, vMax},
            {renderRect.x+renderRect.w, renderRect.y+renderRect.h, uMax, vMin},''')
replace('app/streaming/video/ffmpeg-renderers/dxva2.cpp', '    sample.DstRect.left = dst.x;', '    sample.SrcRect = {src.x, src.y, src.x + src.w, src.y + src.h};\n    sample.DstRect.left = dst.x;')
replace('app/streaming/video/ffmpeg-renderers/sdlvid.cpp', '    SDL_RenderSetViewport(m_Renderer, &dst);', '    SDL_RenderSetViewport(m_Renderer, nullptr);')
replace('app/streaming/video/ffmpeg-renderers/sdlvid.cpp', '    SDL_RenderCopy(m_Renderer, m_Texture, nullptr, nullptr);', '    SDL_RenderCopy(m_Renderer, m_Texture, &src, &dst);')
replace('app/streaming/video/ffmpeg-renderers/d3d11va.cpp', '    renderRect.w = width;\n    renderRect.h = height;', '    renderRect.w = type == Overlay::OverlayAnnotation ? m_DisplayWidth : width;\n    renderRect.h = type == Overlay::OverlayAnnotation ? m_DisplayHeight : height;')
replace('app/streaming/video/ffmpeg-renderers/dxva2.cpp', '    renderRect.w = newSurface->w;\n    renderRect.h = newSurface->h;', '    renderRect.w = type == Overlay::OverlayAnnotation ? m_DisplayWidth : newSurface->w;\n    renderRect.h = type == Overlay::OverlayAnnotation ? m_DisplayHeight : newSurface->h;')
replace('app/streaming/video/ffmpeg-renderers/sdlvid.cpp', '            m_OverlayRects[type].h = newSurface->h;', '            m_OverlayRects[type].h = newSurface->h;\n            if (type == Overlay::OverlayAnnotation) SDL_GetRendererOutputSize(m_Renderer, &m_OverlayRects[type].w, &m_OverlayRects[type].h);')

# D3D11 uses a bottom-left origin. DXVA2 and SDL use a top-left origin.
for renderer, position in [
    ('d3d11va', 'renderRect.x = m_DisplayWidth - width;\n        renderRect.y = 0;'),
    ('dxva2', 'renderRect.x = m_DisplayWidth - newSurface->w;\n        renderRect.y = m_DisplayHeight - newSurface->h;'),
    ('sdlvid', '''int w, h;
                SDL_GetRendererOutputSize(m_Renderer, &w, &h);
                m_OverlayRects[type].x = w - newSurface->w;
                m_OverlayRects[type].y = h - newSurface->h;'''),
]:
    indent = '            ' if renderer == 'sdlvid' else '    '
    anchor = indent + 'else if (type == Overlay::OverlayDebug) {'
    replace(f'app/streaming/video/ffmpeg-renderers/{renderer}.cpp', anchor,
            indent + 'else if (type == Overlay::OverlayPerformance) {\n' +
            indent + '    ' + position + '\n' + indent + '}\n' + anchor)

patch = subprocess.check_output(['git', '-C', str(source), 'diff', '--binary'], text=True, encoding='utf-8')
(extension / 'moonlight-v6.2.0.patch').write_text(patch, encoding='utf-8', newline='\n')
print('Applied LLRemote management extension to pinned Moonlight source.')
