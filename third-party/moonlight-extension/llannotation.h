#pragma once
#include <QJsonObject>
#include <cstdint>
#include "SDL_compat.h"
class NvComputer;
namespace Overlay { class OverlayManager; }

namespace LLAnnotation {
constexpr int EventCode = 0x4c50;
void prepareHostDisplay(NvComputer* computer);
void startSession(NvComputer* computer, SDL_Window* window, int width, int height);
void stopSession();
void viewingChanged(bool enabled);
QJsonObject status();
QJsonObject privacyStatus();
void setClipboardEnabled(bool enabled);
QJsonObject sharingStatus();
bool applySharing(bool open);
bool applyPrivacy(const QJsonObject& patch);
bool apply(const QJsonObject& patch, SDL_Window* window, Overlay::OverlayManager& overlay);
bool handleEvent(const SDL_Event& event, SDL_Window* window, Overlay::OverlayManager& overlay);
void redraw();
void refresh(SDL_Window* window, Overlay::OverlayManager& overlay);
uint64_t viewRevision();
void transformVideoRects(SDL_Rect* source, SDL_Rect* destination, int width, int height);
}
