#pragma once
#include <atomic>
#include <mutex>
#include <utility>

// Shared by SDL's event thread and touch/gamepad timer callbacks.
// Hold the same lock while releasing old input and changing modes so no input
// packet can race past the acknowledgement of viewing mode.
namespace LLRemoteInput {
inline std::recursive_mutex mutex;
inline std::atomic<bool> watching{false};

template<class Function, class... Arguments>
auto send(Function function, Arguments&&... arguments)
    -> decltype(function(std::forward<Arguments>(arguments)...))
{
    std::lock_guard<std::recursive_mutex> lock(mutex);
    if (watching.load()) return 0;
    return function(std::forward<Arguments>(arguments)...);
}
}
