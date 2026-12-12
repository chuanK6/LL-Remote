#include "llannotationhost.h"
#include <QGuiApplication>
#include <QScreen>
#include <QtGui/qscreen_platform.h>
#include <windows.h>
#include <cstdio>
int main(int argc,char** argv) {
    QGuiApplication app(argc,argv);
    int passed=0;
    if(LLAnnotation::hostScreen(QString())!=QGuiApplication::primaryScreen())return 1;
    passed++;
    if(LLAnnotation::hostScreen(QStringLiteral("\\\\.\\DISPLAY99999")))return 2;
    passed++;
    for(auto screen:QGuiApplication::screens()) {
        auto native=screen->nativeInterface<QNativeInterface::QWindowsScreen>();
        if(!native)return 3;
        MONITORINFOEXW info{};info.cbSize=sizeof(info);
        if(!GetMonitorInfoW(native->handle(),reinterpret_cast<MONITORINFO*>(&info)))return 4;
        const auto name=QString::fromWCharArray(info.szDevice);
        if(LLAnnotation::hostScreen(name)!=screen)return 5;
        passed++;
        if(LLAnnotation::hostScreen(name.mid(4).toLower())!=screen)return 6;
        passed++;
    }
    if(passed<4)return 7;
    std::printf("{\"passed\":%d,\"nativeWindowsScreenHandles\":true,\"displayChanged\":false}\n",passed);
    return 0;
}
