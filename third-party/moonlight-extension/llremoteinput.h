#pragma once
#include "llremoteinputgate.h"

// Include after Moonlight's input headers, never before Limelight.h. Gate every
// host-bound input call, including clipboard text and asynchronous timers.
#define LiSendControllerArrivalEvent(...) LLRemoteInput::send(::LiSendControllerArrivalEvent, __VA_ARGS__)
#define LiSendControllerBatteryEvent(...) LLRemoteInput::send(::LiSendControllerBatteryEvent, __VA_ARGS__)
#define LiSendControllerMotionEvent(...) LLRemoteInput::send(::LiSendControllerMotionEvent, __VA_ARGS__)
#define LiSendControllerTouchEvent2(...) LLRemoteInput::send(::LiSendControllerTouchEvent2, __VA_ARGS__)
#define LiSendHighResHScrollEvent(...) LLRemoteInput::send(::LiSendHighResHScrollEvent, __VA_ARGS__)
#define LiSendHighResScrollEvent(...) LLRemoteInput::send(::LiSendHighResScrollEvent, __VA_ARGS__)
#define LiSendHScrollEvent(...) LLRemoteInput::send(::LiSendHScrollEvent, __VA_ARGS__)
#define LiSendKeyboardEvent2(...) LLRemoteInput::send(::LiSendKeyboardEvent2, __VA_ARGS__)
#define LiSendMouseButtonEvent(...) LLRemoteInput::send(::LiSendMouseButtonEvent, __VA_ARGS__)
#define LiSendMouseMoveEvent(...) LLRemoteInput::send(::LiSendMouseMoveEvent, __VA_ARGS__)
#define LiSendMousePositionEvent(...) LLRemoteInput::send(::LiSendMousePositionEvent, __VA_ARGS__)
#define LiSendMultiControllerEvent(...) LLRemoteInput::send(::LiSendMultiControllerEvent, __VA_ARGS__)
#define LiSendPenEvent(...) LLRemoteInput::send(::LiSendPenEvent, __VA_ARGS__)
#define LiSendScrollEvent(...) LLRemoteInput::send(::LiSendScrollEvent, __VA_ARGS__)
#define LiSendTouchEvent(...) LLRemoteInput::send(::LiSendTouchEvent, __VA_ARGS__)
#define LiSendUtf8TextEvent(...) LLRemoteInput::send(::LiSendUtf8TextEvent, __VA_ARGS__)
