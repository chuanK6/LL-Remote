void SdlInputHandler::llRemoteSetViewing(bool enabled)
{
    {
        std::lock_guard<std::recursive_mutex> lock(LLRemoteInput::mutex);
        if (enabled == LLRemoteInput::watching.load()) return;
        if (enabled) {
            // Release input before blocking new packets. These are cleanup
            // releases of the old normal mode, never user input in viewing mode.
            raiseAllKeys();
            for (int button = BUTTON_LEFT; button <= BUTTON_X2; ++button) {
                LiSendMouseButtonEvent(BUTTON_ACTION_RELEASE, button);
            }
            for (int i = 0; i < MAX_GAMEPADS; ++i) {
                auto& state = m_GamepadState[i];
                if (state.controller && state.index >= 0) {
                    LiSendMultiControllerEvent(state.index, m_GamepadMask, 0, 0, 0, 0, 0, 0, 0);
                }
            }
            LiSendTouchEvent(LI_TOUCH_EVENT_CANCEL_ALL, 0, 0, 0, 0, 0, 0, LI_ROT_UNKNOWN);
            LiSendPenEvent(LI_TOUCH_EVENT_CANCEL, LI_TOOL_TYPE_PEN, 0, 0, 0, 0, 0, 0, LI_ROT_UNKNOWN, LI_TILT_UNKNOWN);
        }
        LLRemoteInput::watching.store(enabled);
    }
    // Timers can call the guarded sender; remove them outside the sender lock.
    SDL_RemoveTimer(m_LongPressTimer); m_LongPressTimer = 0;
    SDL_RemoveTimer(m_LeftButtonReleaseTimer); m_LeftButtonReleaseTimer = 0;
    SDL_RemoveTimer(m_RightButtonReleaseTimer); m_RightButtonReleaseTimer = 0;
    SDL_RemoveTimer(m_DragTimer); m_DragTimer = 0;
    for (int i = 0; i < MAX_GAMEPADS; ++i) {
        auto& state = m_GamepadState[i];
        SDL_RemoveTimer(state.mouseEmulationTimer);
        state.mouseEmulationTimer = 0;
        state.buttons = 0;
        state.lt = state.rt = 0;
        state.lsX = state.lsY = state.rsX = state.rsY = 0;
        state.emulatedClickpadButtonDown = false;
    }
    m_KeysDown.clear();
    m_NumFingersDown = 0;
    m_DragButton = 0;
    SDL_zero(m_TouchDownEvent);
    m_MouseWasInVideoRegion = false;
    m_PendingMouseButtonsAllUpOnVideoRegionLeave = false;
    // Discard queued physical input from the previous mode, including held-key
    // repeats. Normal mode resumes on fresh input, without replaying old clicks.
    SDL_FlushEvents(SDL_KEYDOWN, SDL_MOUSEWHEEL);
    SDL_FlushEvents(SDL_FINGERDOWN, SDL_FINGERMOTION);
    SDL_FlushEvents(SDL_CONTROLLERAXISMOTION, SDL_CONTROLLERBUTTONUP);
    setCaptureActive(false);
    SDL_CaptureMouse(SDL_FALSE);
    SDL_ShowCursor(SDL_ENABLE);
}
