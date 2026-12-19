#include <QImage>
#include "placementaudio.h"
#include <algorithm>
#include <cmath>
#ifdef STRATA_AUDIO
#include <SDL3/SDL_audio.h>
#include <SDL3/SDL_init.h>
#endif

namespace {
constexpr int rate = 48000;
struct Timbre {
    float pitch, overtone, noise, decay;
};
Timbre timbre(Id id) {
    auto name = base(nameOf(id)).section(':', -1);
    auto matches = [&](std::initializer_list<const char *> groups) {
        return std::ranges::any_of(groups, [&](auto group) { return name.contains(group); });
    };
    if (matches({"glass", "ice", "crystal", "amethyst"}))
        return {1130, 1.53f, .13f, 35};
    if (matches({"iron", "copper", "gold", "chain", "anvil", "lantern"}))
        return {490, 2.71f, .21f, 33};
    if (matches({"leaves", "grass", "sand", "dirt", "gravel", "wool", "mud", "snow", "moss"}))
        return {128, 2.41f, .89f, 48};
    if (matches({"oak", "spruce", "cherry", "birch", "jungle", "mangrove", "bamboo", "acacia", "wood",
                 "plank", "chest", "barrel", "crimson", "warped"}))
        return {287, 1.79f, .28f, 57};
    return {188, 3.27f, .54f, 64};
}
} // namespace

std::vector<float> PlacementAudio::impact(Id id, bool remove, unsigned seed) {
    auto [pitch, ratio, grit, decay] = timbre(id);
    // A soft low thump, two short material resonances and a filtered
    // transient. Breaking has a second, smaller burst of debris.
    auto noise = [&] {
        seed = 1664525u * seed + 1013904223u;
        return float(seed >> 8) / 8388608.f - 1.f;
    };
    pitch *= (1.f + .055f * noise()) * (remove ? 1.18f : 1.f);
    std::vector<float> out(rate * (remove ? 14 : 11) / 100);
    float low = 0, mid = 0;
    for (size_t i = 0; i < out.size(); ++i) {
        float t = float(i) / rate;
        float phase = 6.2831853f * t * pitch;
        float contact = std::sin(phase) + .57f * std::sin(phase * ratio);
        float body = std::sin(6.2831853f * t * (103.f - 350.f * t));
        mid += (noise() - mid) * .32f;
        low += (mid - low) * .06f;
        float burst = std::exp(-t * 54.f);
        if (remove)
            burst += .62f * std::exp(-std::abs(t - .037f) * 70.f);
        auto fade = std::min({1.f, t * 850.f, float(out.size() - i - 1) / 576.f});
        out[i] = .126f * fade *
                 (body * (remove ? .27f : .68f) * std::exp(-t * 44.f) +
                  contact * (1.f - grit) * .45f * std::exp(-t * decay) +
                  (mid - low) * grit * (remove ? 2.6f : 1.8f) * burst);
    }
    return out;
}

PlacementAudio::~PlacementAudio() {
    enable(false);
}

#ifdef STRATA_AUDIO
bool PlacementAudio::supported() {
    return true;
}
bool PlacementAudio::enable(bool on) {
    if (bool(device) == on)
        return true;
    if (!on) {
        SDL_CloseAudioDevice(device);
        device = 0;
        for (auto &voice : voices)
            if (voice) {
                SDL_DestroyAudioStream(voice);
                voice = nullptr;
            }
        SDL_QuitSubSystem(SDL_INIT_AUDIO);
        return true;
    }
    if (!SDL_InitSubSystem(SDL_INIT_AUDIO))
        return false;
    SDL_AudioSpec format{SDL_AUDIO_F32, 1, rate};
    device = SDL_OpenAudioDevice(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &format);
    if (!device) {
        SDL_QuitSubSystem(SDL_INIT_AUDIO);
        return false;
    }
    for (auto &voice : voices) {
        voice = SDL_CreateAudioStream(&format, &format);
        if (!voice) {
            enable(false);
            return false;
        }
    }
    if (!SDL_BindAudioStreams(device, voices.data(), voices.size()) || !SDL_ResumeAudioDevice(device)) {
        enable(false);
        return false;
    }
    return true;
}
void PlacementAudio::play(Id id, bool remove) {
    if (!device || !id)
        return;
    // Let short sounds overlap. Pick an idle stream rather than cutting
    // off a waveform mid-sample or queueing a backlog of late clicks.
    auto voice = std::ranges::find_if(voices, [](auto v) { return SDL_GetAudioStreamQueued(v) == 0; });
    if (voice == voices.end())
        return;
    auto samples = impact(id, remove, ++sequence * 0x9e3779b9u);
    SDL_PutAudioStreamData(*voice, samples.data(), samples.size() * sizeof(float));
    SDL_FlushAudioStream(*voice);
}
#else
bool PlacementAudio::supported() {
    return false;
}
bool PlacementAudio::enable(bool on) {
    return !on;
}
void PlacementAudio::play(Id, bool) {}
#endif
