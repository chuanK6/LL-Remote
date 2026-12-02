#ifdef NDEBUG
#undef NDEBUG
#endif
#include "llannotationhost.cpp"
#include <dwmapi.h>
#include <QJsonDocument>
#include <cassert>

static QJsonObject inspect(HWND window) {
    SetLastError(0);
    const bool applied = SetWindowDisplayAffinity(window, 0x11) != FALSE;
    const auto error = applied ? 0 : GetLastError();
    DWORD affinity = 0; const bool read = GetWindowDisplayAffinity(window, &affinity) != FALSE;
    DWORD process = 0; GetWindowThreadProcessId(window, &process);
    return {{"applied", applied}, {"error", int(error)}, {"read", read}, {"affinity", int(affinity)},
        {"style", QString::number(GetWindowLongPtr(window, GWL_STYLE), 16)}, {"exStyle", QString::number(GetWindowLongPtr(window, GWL_EXSTYLE), 16)},
        {"topLevel", GetAncestor(window, GA_ROOT) == window}, {"owned", process == GetCurrentProcessId()}};
}
int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    LLAnnotation::Document document;
    LLAnnotation::PenWindow window(document, QGuiApplication::primaryScreen());
    auto hwnd = reinterpret_cast<HWND>(window.winId());
    BOOL composition = FALSE; DwmIsCompositionEnabled(&composition);
    QJsonObject result{{"dwmComposed", composition != FALSE}, {"qtHidden", inspect(hwnd)}};
    assert(window.excludeCapture());
    result["realCaptureMode"] = window.hostCaptured ? "captured" : "local";
    result["realCaptureError"] = int(window.captureError);
    auto screen = window.screen()->geometry(); window.setGeometry(screen.right() - 65, screen.bottom() - 65, 64, 64);
    window.show(); QCoreApplication::processEvents();
    result["qtShown"] = inspect(hwnd);
    const auto previousStyle = GetWindowLongPtr(hwnd, GWL_EXSTYLE);
    SetWindowLongPtr(hwnd, GWL_EXSTYLE, previousStyle & ~WS_EX_NOREDIRECTIONBITMAP);
    result["qtRedirected"] = inspect(hwnd);
    window.setGeometry(screen); QCoreApplication::processEvents();
    DWORD expandedAffinity = 0;
    const bool expanded = GetWindowDisplayAffinity(hwnd, &expandedAffinity) != FALSE;
    result["affinityAfterExpansion"] = int(expandedAffinity);
    if (!window.hostCaptured) assert(expanded && expandedAffinity == 0x11);
    window.hide();
    QWindow opaque;
    opaque.setSurfaceType(QSurface::RasterSurface);
    opaque.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint | Qt::WindowDoesNotAcceptFocus);
    opaque.resize(64, 64); opaque.create();
    result["qtOpaqueHidden"] = inspect(reinterpret_cast<HWND>(opaque.winId()));
    WNDCLASSW cls{}; cls.lpfnWndProc = DefWindowProcW; cls.hInstance = GetModuleHandleW(nullptr); cls.lpszClassName = L"LLAnnotationCaptureProbe";
    RegisterClassW(&cls);
    HWND native = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        cls.lpszClassName, L"", WS_POPUP, 0, 0, 64, 64, nullptr, nullptr, cls.hInstance, nullptr);
    result["nativeLayeredHidden"] = inspect(native);
    DestroyWindow(native);
    LLAnnotation::CaptureApi unsupported;
    unsupported.set = [](HWND, DWORD affinity) -> BOOL { return affinity == 0; };
    unsupported.get = [](HWND, DWORD* affinity) -> BOOL { *affinity = 0; return TRUE; };
    unsupported.error = [] { return DWORD(87); };
    assert(window.excludeCapture(unsupported) && window.hostCaptured && window.captureError == 87);
    DWORD simulatedAffinity = 0;
    LLAnnotation::CaptureApi older;
    older.set = [&simulatedAffinity](HWND, DWORD affinity) -> BOOL { simulatedAffinity = affinity == 0x11 ? 1 : affinity; return TRUE; };
    older.get = [&simulatedAffinity](HWND, DWORD* affinity) -> BOOL { *affinity = simulatedAffinity; return TRUE; };
    assert(window.excludeCapture(older) && window.hostCaptured && simulatedAffinity == 0);
    LLAnnotation::CaptureApi unsafe;
    unsafe.set = [](HWND, DWORD affinity) -> BOOL { return affinity != 0; };
    unsafe.get = [](HWND, DWORD* affinity) -> BOOL { *affinity = 1; return TRUE; };
    unsafe.error = [] { return DWORD(5); };
    assert(!window.excludeCapture(unsafe));
    result["unsupportedFallbackTest"] = true;
    result["olderWindowsBlackoutPreventionTest"] = true;
    result["unsafeResetRejectedTest"] = true;
    fprintf(stdout, "%s\n", QJsonDocument(result).toJson(QJsonDocument::Compact).constData());
}
