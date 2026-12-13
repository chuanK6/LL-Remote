#include "llprivacyscreen.h"
#include <QBackingStore>
#include <QDir>
#include <QGuiApplication>
#include <QImageReader>
#include <QLibrary>
#include <QPainter>
#include <QPointer>
#include <QRegularExpression>
#include <QScreen>
#include <QWindow>
#include <array>
#include <vector>

#ifdef Q_OS_WIN32
#define NOMINMAX
#include <windows.h>
#include <physicalmonitorenumerationapi.h>
#include <lowlevelmonitorconfigurationapi.h>
#include <QtGui/qscreen_platform.h>

namespace {
bool windowsVirtualDigitizer(POINTER_DEVICE_TYPE type, const QString& product, const QString& rawName) {
    // Both APIs must name the same instance in their respective namespaces.
    if (!product.startsWith(QStringLiteral("\\??\\")) || !rawName.startsWith(QStringLiteral("\\\\?\\")))
        return false;
    const auto name = QStringView(product).sliced(4);
    if (name.compare(QStringView(rawName).sliced(4), Qt::CaseInsensitive) != 0) return false;
    if (name.compare(u"VIRTUAL_DIGITIZER", Qt::CaseInsensitive) == 0)
        return type == POINTER_DEVICE_TYPE_TOUCH;

    // CreateSyntheticPointerDevice exposes separate touch and pen instances.
    // Do not exempt HID interfaces or arbitrary Microsoft-branded devices.
    static const QRegularExpression synthetic(
        QStringLiteral("\\AMicrosoft HID RID\\\\000D_(0004|0002)\\\\[0-9]{1,10}\\z"),
        QRegularExpression::CaseInsensitiveOption);
    const auto match = synthetic.matchView(name);
    if (!match.hasMatch()) return false;
    return match.capturedView(1) == u"0004" ? type == POINTER_DEVICE_TYPE_TOUCH
                                          : type == POINTER_DEVICE_TYPE_INTEGRATED_PEN;
}

QString rawDeviceName(HANDLE device) {
    std::array<wchar_t, 1024> name{};
    UINT length = UINT(name.size());
    const UINT written = GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, name.data(), &length);
    if (!written || written >= name.size()) return {};
    name[written] = L'\0';
    return QString::fromWCharArray(name.data());
}

template<class NameLookup>
QString classifyDigitizers(int flags, const POINTER_DEVICE_INFO* devices, UINT32 count, NameLookup lookup) {
    // NID_READY also reports Windows' software digitizer. An additional
    // physical device must still veto protection even if it appears last.
    if (!count && (flags & (NID_INTEGRATED_TOUCH | NID_EXTERNAL_TOUCH |
                            NID_INTEGRATED_PEN | NID_EXTERNAL_PEN)))
        return QStringLiteral("digitizerUnknown");
    for (UINT32 i = 0; i < count; ++i) {
        const auto& device = devices[i];
        const auto product = QString::fromWCharArray(device.productString,
            int(wcsnlen(device.productString, POINTER_DEVICE_PRODUCT_STRING_MAX)));
        const auto rawName = lookup(device.device);
        if (rawName.isEmpty()) return QStringLiteral("digitizerRead");
        if (windowsVirtualDigitizer(device.pointerDeviceType, product, rawName)) continue;
        if (rawName.startsWith(QStringLiteral("\\\\?\\Microsoft HID RID\\"), Qt::CaseInsensitive) ||
            rawName.compare(QStringLiteral("\\\\?\\VIRTUAL_DIGITIZER"), Qt::CaseInsensitive) == 0)
            return QStringLiteral("digitizerMismatch");
        switch (device.pointerDeviceType) {
        case POINTER_DEVICE_TYPE_TOUCH:
            return rawName.startsWith(QStringLiteral("\\\\?\\HID#"), Qt::CaseInsensitive)
                ? QStringLiteral("touchHid") : QStringLiteral("touchOther");
        case POINTER_DEVICE_TYPE_INTEGRATED_PEN:
        case POINTER_DEVICE_TYPE_EXTERNAL_PEN: return QStringLiteral("penDevice");
        case POINTER_DEVICE_TYPE_TOUCH_PAD: return QStringLiteral("touchPad");
        default: return QStringLiteral("digitizerUnknown");
        }
    }
    return {};
}

QString digitizerError() {
    const int flags = GetSystemMetrics(SM_DIGITIZER);
    UINT32 count = 0;
    if (!GetPointerDevices(&count, nullptr) || count > 128)
        return QStringLiteral("digitizerUnknown");
    std::vector<POINTER_DEVICE_INFO> devices(count);
    if (count && (!GetPointerDevices(&count, devices.data()) || count > devices.size()))
        return QStringLiteral("digitizerUnknown");
    return classifyDigitizers(flags, devices.data(), count, rawDeviceName);
}

class Cover final : public QWindow {
    QBackingStore backing{this};
    QImage image;
public:
    Cover(QScreen* screen, const QImage& wallpaper) : image(wallpaper) {
        setSurfaceType(QSurface::RasterSurface);
        setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint |
                 Qt::WindowTransparentForInput | Qt::WindowDoesNotAcceptFocus);
        setScreen(screen);
        setGeometry(screen->geometry());
        create();
    }
    bool excluded(bool set = false) {
        const auto window = reinterpret_cast<HWND>(winId());
        constexpr DWORD excludeFromCapture = 0x11;
        DWORD affinity = 0;
        return (!set || SetWindowDisplayAffinity(window, excludeFromCapture)) &&
            GetWindowDisplayAffinity(window, &affinity) && affinity == excludeFromCapture;
    }
protected:
    void exposeEvent(QExposeEvent*) override {
        if (!isExposed()) return;
        const QRect rect(QPoint(0, 0), size());
        backing.resize(rect.size());
        backing.beginPaint(rect);
        QPainter painter(backing.paintDevice());
        painter.fillRect(rect, Qt::black);
        const auto size = image.size().scaled(rect.size(), Qt::KeepAspectRatioByExpanding);
        const QRect target(QPoint((rect.width() - size.width()) / 2, (rect.height() - size.height()) / 2), size);
        painter.setRenderHint(QPainter::SmoothPixmapTransform);
        painter.drawImage(target, image);
        painter.end();
        backing.endPaint();
        backing.flush(rect);
    }
};

class LocalInput {
    inline static LocalInput* active = nullptr;
    HHOOK keyboard = nullptr, mouse = nullptr;
    std::array<bool, 256> keyDown{};
    bool emergency = false;

    static LRESULT CALLBACK keyboardEvent(int code, WPARAM message, LPARAM argument) {
        const auto event = reinterpret_cast<const KBDLLHOOKSTRUCT*>(argument);
        if (code != HC_ACTION || !active || (event->flags & LLKHF_INJECTED))
            return CallNextHookEx(nullptr, code, message, argument);
        if (event->vkCode < active->keyDown.size()) {
            const bool down = !(event->flags & LLKHF_UP);
            active->keyDown[event->vkCode] = down;
            const auto& keys = active->keyDown;
            if (down && event->vkCode == VK_F12 && (keys[VK_LCONTROL] || keys[VK_RCONTROL]) &&
                (keys[VK_LMENU] || keys[VK_RMENU]) && (keys[VK_LSHIFT] || keys[VK_RSHIFT]))
                active->emergency = true;
        }
        return 1;
    }
    static LRESULT CALLBACK mouseEvent(int code, WPARAM message, LPARAM argument) {
        const auto event = reinterpret_cast<const MSLLHOOKSTRUCT*>(argument);
        if (code != HC_ACTION || !active || (event->flags & LLMHF_INJECTED))
            return CallNextHookEx(nullptr, code, message, argument);
        return 1;
    }
public:
    ~LocalInput() { stop(); }
    bool start() {
        if (active) return false;
        keyDown.fill(false);
        emergency = false;
        const auto module = GetModuleHandleW(nullptr);
        keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, keyboardEvent, module, 0);
        mouse = SetWindowsHookExW(WH_MOUSE_LL, mouseEvent, module, 0);
        if (!keyboard || !mouse) {
            stop();
            return false;
        }
        active = this;
        return true;
    }
    bool released() const { return emergency; }
    void stop() {
        if (active == this) active = nullptr;
        if (keyboard) UnhookWindowsHookEx(keyboard);
        if (mouse) UnhookWindowsHookEx(mouse);
        keyboard = mouse = nullptr;
    }
};

class MonitorStandby {
    static constexpr BYTE power = 0xD6;
    static constexpr DWORD on = 1, standby = 2;
    QLibrary library{QStringLiteral("dxva2")};
    decltype(&GetNumberOfPhysicalMonitorsFromHMONITOR) count = nullptr;
    decltype(&GetPhysicalMonitorsFromHMONITOR) open = nullptr;
    decltype(&DestroyPhysicalMonitors) close = nullptr;
    decltype(&GetVCPFeatureAndVCPFeatureReply) get = nullptr;
    decltype(&SetVCPFeature) set = nullptr;
    std::vector<PHYSICAL_MONITOR> monitors;
    size_t changed = 0;

    bool hasPower(const PHYSICAL_MONITOR& monitor, DWORD expected) const {
        DWORD value = 0;
        return get(monitor.hPhysicalMonitor, power, nullptr, &value, nullptr) && value == expected;
    }
public:
    ~MonitorStandby() { restore(); }
    bool prepare(const QList<QScreen*>& screens) {
        count = reinterpret_cast<decltype(count)>(library.resolve("GetNumberOfPhysicalMonitorsFromHMONITOR"));
        open = reinterpret_cast<decltype(open)>(library.resolve("GetPhysicalMonitorsFromHMONITOR"));
        close = reinterpret_cast<decltype(close)>(library.resolve("DestroyPhysicalMonitors"));
        get = reinterpret_cast<decltype(get)>(library.resolve("GetVCPFeatureAndVCPFeatureReply"));
        set = reinterpret_cast<decltype(set)>(library.resolve("SetVCPFeature"));
        if (!count || !open || !close || !get || !set) return false;
        for (auto* screen : screens) {
            const auto native = screen->nativeInterface<QNativeInterface::QWindowsScreen>();
            DWORD number = 0;
            if (!native || !count(native->handle(), &number) || number != 1) return false;
            PHYSICAL_MONITOR monitor{};
            if (!open(native->handle(), number, &monitor)) return false;
            monitors.push_back(monitor);
            if (!hasPower(monitor, on)) return false;
        }
        return !monitors.empty();
    }
    bool sleep() {
        for (const auto& monitor : monitors) {
            ++changed;
            if (!set(monitor.hPhysicalMonitor, power, standby) || !hasPower(monitor, standby)) return false;
        }
        return true;
    }
    bool restore() {
        bool restored = true;
        for (size_t index = 0; index < changed; ++index) {
            const auto handle = monitors[index].hPhysicalMonitor;
            if (!set(handle, power, on) && !set(handle, power, on)) restored = false;
        }
        changed = 0;
        if (!monitors.empty()) close(DWORD(monitors.size()), monitors.data());
        monitors.clear();
        return restored;
    }
};
}
#endif

namespace LLAnnotation {
struct PrivacyScreen::State {
#ifdef Q_OS_WIN32
    LocalInput input;
    MonitorStandby power;
    std::vector<std::unique_ptr<Cover>> covers;
    QList<QPointer<QScreen>> screens;
    bool active = false;
#endif
};

PrivacyScreen::PrivacyScreen() : state(std::make_unique<State>()) {}
PrivacyScreen::~PrivacyScreen() { stop(); }

QString PrivacyScreen::apply(const QString& mode, int wallpaper) {
#ifdef Q_OS_WIN32
    if (!stop()) return QStringLiteral("restore");
    if (mode == "disabled") return {};
    const auto screens = QGuiApplication::screens();
    if (screens.isEmpty()) return QStringLiteral("display");
    if (const auto error = digitizerError(); !error.isEmpty()) return error;
    if (mode == "wallpaper") {
        const QDir directory(qEnvironmentVariable("LLREMOTE_PRIVACY_WALLPAPERS"));
        QImageReader reader(directory.filePath(QString::number(wallpaper) + ".png"), "png");
        const auto image = reader.read();
        if (image.isNull()) return QStringLiteral("wallpaper");
        for (auto* screen : screens) {
            auto cover = std::make_unique<Cover>(screen, image);
            if (!cover->excluded(true)) { stop(); return QStringLiteral("capture"); }
            state->covers.push_back(std::move(cover));
        }
    } else if (!state->power.prepare(screens)) {
        stop();
        return QStringLiteral("power");
    }
    for (auto* screen : screens) state->screens.append(screen);
    if (mode == "off" && !state->power.sleep())
        return stop() ? QStringLiteral("power") : QStringLiteral("restore");
    if (!state->input.start()) return stop() ? QStringLiteral("input") : QStringLiteral("restore");
    for (const auto& cover : state->covers) cover->show();
    state->active = true;
    return {};
#else
    Q_UNUSED(mode);
    Q_UNUSED(wallpaper);
    return QStringLiteral("unsupported");
#endif
}

QString PrivacyScreen::check() {
#ifdef Q_OS_WIN32
    if (!state->active) return {};
    if (state->input.released()) return QStringLiteral("localRelease");
    if (const auto error = digitizerError(); !error.isEmpty()) return error;
    const auto current = QGuiApplication::screens();
    if (current.size() != state->screens.size()) return QStringLiteral("display");
    for (const auto& screen : state->screens)
        if (!screen || !current.contains(screen.data())) return QStringLiteral("display");
    for (const auto& cover : state->covers)
        if (!cover->isVisible() || !cover->screen() || cover->geometry() != cover->screen()->geometry() || !cover->excluded())
            return QStringLiteral("capture");
#endif
    return {};
}

bool PrivacyScreen::stop() {
#ifdef Q_OS_WIN32
    state->active = false;
    state->input.stop();
    state->covers.clear();
    state->screens.clear();
    return state->power.restore();
#else
    return true;
#endif
}
}
