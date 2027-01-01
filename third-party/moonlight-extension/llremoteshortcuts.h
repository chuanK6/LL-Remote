#pragma once
#include <QJsonObject>
#include <SDL.h>
#include <array>
#include <vector>

// Owned by the SDL session thread. The LL parent supplies only the bindings
// for this stream, both at launch and on an acknowledged settings update.
class LLRemoteShortcuts {
    struct Binding {
        QByteArray action;
        SDL_Keycode key;
        Uint16 modifiers;
    };
    std::vector<Binding> bindings;
    std::array<bool, SDL_NUM_SCANCODES> consumed{};

public:
    void set(const QJsonObject& shortcuts) {
        bindings.clear();
        for (auto it = shortcuts.constBegin(); it != shortcuts.constEnd(); ++it) {
            const auto action = it.key().toLatin1();
            if (action.isEmpty() || action.size() > 32) continue;
            bool valid = true;
            for (const char c : action)
                if (!(c >= 'a' && c <= 'z') && !(c >= 'A' && c <= 'Z')) valid = false;
            if (!valid) continue;
            const auto binding = it.value().toObject();
            const auto key = SDL_GetKeyFromName(binding["key"].toString().toLatin1().constData());
            const Uint16 modifiers = (binding["ctrl"].toBool() ? 1 : 0) |
                                     (binding["alt"].toBool() ? 2 : 0) |
                                     (binding["shift"].toBool() ? 4 : 0);
            const bool function = key >= SDLK_F1 && key <= SDLK_F12;
            if (!function && !(modifiers && ((key >= SDLK_a && key <= SDLK_z) ||
                                              (key >= SDLK_0 && key <= SDLK_9)))) continue;
            if ((modifiers == 7 && key == SDLK_F12) || (modifiers == 2 && key == SDLK_F4)) continue;
            bindings.push_back({action, key, modifiers});
        }
    }

    bool consume(const SDL_KeyboardEvent& event, QByteArray& action) {
        action.clear();
        const auto scan = event.keysym.scancode;
        const bool known = scan > SDL_SCANCODE_UNKNOWN && scan < SDL_NUM_SCANCODES;
        if (event.state == SDL_RELEASED) {
            if (!known || !consumed[scan]) return false;
            consumed[scan] = false;
            return true;
        }
        if (event.repeat) return known && consumed[scan];
        if (known) consumed[scan] = false;
        const auto mods = event.keysym.mod;
        if (event.state != SDL_PRESSED || (mods & (KMOD_GUI | KMOD_MODE))) return false;
        const Uint16 mask = (mods & KMOD_CTRL ? 1 : 0) | (mods & KMOD_ALT ? 2 : 0) | (mods & KMOD_SHIFT ? 4 : 0);
        // Prefer the keyboard layout's logical key before falling back to
        // scancodes, matching Moonlight's treatment of non-Latin layouts.
        for (const bool byScan : {false, true}) {
            for (const auto& binding : bindings) {
                if (binding.modifiers != mask) continue;
                if (byScan ? (!known || scan != SDL_GetScancodeFromKey(binding.key)) :
                             event.keysym.sym != binding.key) continue;
                if (known) consumed[scan] = true;
                action = binding.action;
                return true;
            }
        }
        return false;
    }
};
