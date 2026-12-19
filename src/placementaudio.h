#pragma once
#include "world.h"
#include <array>

// Mono, 48 kHz. Placement feedback is generated locally, independently of
// the game installation. SDL is an optional playback backend.
struct PlacementAudio {
    PlacementAudio() = default;
    PlacementAudio(const PlacementAudio &) = delete;
    ~PlacementAudio();
    static bool supported();
    bool enable(bool on);
    void play(Id material, bool remove);
    static std::vector<float> impact(Id material, bool remove, unsigned seed);

  private:
    quint32 device = 0;
    std::array<struct SDL_AudioStream *, 3> voices{};
    unsigned sequence = 0;
};
