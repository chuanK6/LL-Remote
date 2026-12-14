bool Session::llRemoteRequest(const QJsonObject& request)
{
    const auto action = request["action"].toString();
    const auto payload = request["payload"].toObject();
    if (action == "disconnect") {
        setShouldExit(false);
        Q_ASSERT(m_ShouldExit);
        return true;
    }
    if (action == "input") {
        m_InputHandler->raiseAllKeys();
        m_InputHandler->setCaptureActive(payload["toggle"].toBool() && !m_InputHandler->isCaptureActive());
        return true;
    }
    if (action != "apply") return false;
    const auto patch = payload["patch"].toObject();
    const auto preferences = payload["preferences"].toObject();
    const auto kind = patch["kind"].toString();
    if (kind == "viewing") {
        if (!patch["enabled"].isBool()) return false;
        m_InputHandler->llRemoteSetViewing(patch["enabled"].toBool());
        LLAnnotation::viewingChanged(patch["enabled"].toBool());
        LLAnnotation::refresh(m_Window, m_OverlayManager);
        return true;
    }
    if (kind == "sharing") {
        return patch["open"].isBool() && LLAnnotation::applySharing(patch["open"].toBool());
    }
    if (kind == "privacyScreen") {
        return LLAnnotation::applyPrivacy(patch);
    }
    if (kind == "annotationToolbar" || kind == "annotation" || kind == "view") {
        return LLAnnotation::apply(patch, m_Window, m_OverlayManager);
    }
    if (kind == "shortcuts") {
        m_InputHandler->llRemoteSetShortcuts(payload["shortcuts"].toObject());
        return true;
    }
    if (kind == "mouse") {
        const bool absolute = preferences["mouseMode"].toString() == "office";
        m_Preferences->absoluteMouseMode = absolute;
        m_InputHandler->raiseAllKeys();
        m_InputHandler->setCaptureActive(false);
        m_InputHandler->llRemoteSetMouseMode(absolute);
        return true;
    }
    else if ((kind == "window" || kind == "windowAspect") && m_Window) {
        const bool adjustingAspect = kind == "windowAspect";
        const auto mode = preferences["windowMode"].toString();
        const Uint32 target = mode == "windowed" ? 0 :
            mode == "fullscreen" ? SDL_WINDOW_FULLSCREEN : SDL_WINDOW_FULLSCREEN_DESKTOP;
        const auto current = SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN_DESKTOP;
        if (adjustingAspect && (current != 0 || target != 0)) return false;
        if (current != target) {
            // Release the exclusive display mode before entering desktop fullscreen.
            if (current != 0 && !setFullscreenMode(0)) return false;
            if (target != 0 && !setFullscreenMode(target)) return false;
        }
        if ((SDL_GetWindowFlags(m_Window) & SDL_WINDOW_FULLSCREEN_DESKTOP) != target) return false;
        if (target == 0) {
            SDL_Rect usable{};
            if (SDL_GetDisplayUsableBounds(SDL_GetWindowDisplayIndex(m_Window), &usable) != 0) {
                return !adjustingAspect;
            }
            int width, height;
            SDL_GetWindowSize(m_Window, &width, &height);
            // Some Windows drivers restore a maximized or monitor-sized window.
            const bool oversized = (SDL_GetWindowFlags(m_Window) & SDL_WINDOW_MAXIMIZED) ||
                                   width >= usable.w || height >= usable.h;
            const auto aspect = preferences["windowAspect"].toString().toLatin1();
            if (adjustingAspect || oversized || (current != 0 && !aspect.isEmpty() && aspect != "stream")) {
                if (oversized) SDL_RestoreWindow(m_Window);
                int top = 0, left = 0, bottom = 0, right = 0;
                SDL_GetWindowBordersSize(m_Window, &top, &left, &bottom, &right);
                const int maxWidth = qMax(1, usable.w - left - right);
                const int maxHeight = qMax(1, usable.h - top - bottom);
                const auto size = llWindowSize(aspect, m_StreamConfig.width, m_StreamConfig.height,
                                              oversized ? maxWidth * 4 / 5 : maxWidth,
                                              oversized ? maxHeight * 4 / 5 : qMin(height, maxHeight));
                int x, y;
                SDL_GetWindowPosition(m_Window, &x, &y);
                SDL_SetWindowSize(m_Window, size.w, size.h);
                SDL_SetWindowPosition(m_Window,
                                      qBound(usable.x + left, x + (width - size.w) / 2,
                                             usable.x + left + maxWidth - size.w),
                                      qBound(usable.y + top, y + (height - size.h) / 2,
                                             usable.y + top + maxHeight - size.h));
            }
        } else {
            m_FullScreenFlag = target;
        }
        return true;
    }
    else if (kind == "audio") {
        return LLRemoteBridge::applyAudio(preferences["volume"].toInt(75), preferences["muted"].toBool());
    }
    return false;
}

static SDL_Rect llWindowSize(const QByteArray& aspect, int streamWidth, int streamHeight, int maxWidth, int maxHeight)
{
    SDL_Rect source{0, 0, streamWidth, streamHeight};
    const auto separator = aspect.indexOf(':');
    if (separator > 0) {
        const int width = aspect.first(separator).toInt();
        const int height = aspect.sliced(separator + 1).toInt();
        if (width > 0 && width <= 32 && height > 0 && height <= 32) {
            source.w = width;
            source.h = height;
        }
    }
    SDL_Rect size{0, 0, qMax(1, maxWidth), qMax(1, maxHeight)};
    StreamUtils::scaleSourceToDestinationSurface(&source, &size);
    size.w = qMax(1, size.w);
    size.h = qMax(1, size.h);
    return size;
}
