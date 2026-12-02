#include <atomic>
#include <cassert>
#include <thread>
#include <vector>
#include "llremoteinputgate.h"

int main()
{
    std::atomic<int> packets{0};
    auto sendPacket = [&packets](int value) { ++packets; return value; };
    assert(LLRemoteInput::send(sendPacket, 7) == 7);
    LLRemoteInput::watching.store(true);
    assert(LLRemoteInput::send(sendPacket, 9) == 0);
    assert(packets == 1);

    // Simulate input and timer senders contending with mode acknowledgement.
    LLRemoteInput::watching.store(false);
    std::atomic<bool> finish{false};
    std::vector<std::thread> senders;
    for (int i = 0; i < 4; ++i) {
        senders.emplace_back([&] {
            while (!finish.load()) LLRemoteInput::send(sendPacket, 1);
        });
    }
    int acknowledged;
    {
        std::lock_guard<std::recursive_mutex> lock(LLRemoteInput::mutex);
        // Cleanup releases can use the guarded sender while holding its lock.
        assert(LLRemoteInput::send(sendPacket, 3) == 3);
        LLRemoteInput::watching.store(true);
        acknowledged = packets.load();
    }
    for (int i = 0; i < 1000; ++i) assert(LLRemoteInput::send(sendPacket, i) == 0);
    finish.store(true);
    for (auto& sender : senders) sender.join();
    assert(packets == acknowledged);
    LLRemoteInput::watching.store(false);
    assert(LLRemoteInput::send(sendPacket, 5) == 5);
    assert(packets == acknowledged + 1);
}
