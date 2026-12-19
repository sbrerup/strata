#pragma once
#include "world.h"
#include <array>

struct Editor;

struct MaterialMix {
    std::array<Id, 9> items{};
    std::array<int, 9> weights{};
    Id source = 0; // Zero matches every occupied material.
    quint32 seed = 1;
};
struct MixResult {
    std::array<qint64, 9> counts{};
    qint64 changed = 0, protectedCells = 0;
};

// Preview and apply use the same traversal. The caller owns the undo transaction.
MixResult runMix(World &w, Box area, const MaterialMix &mix, bool apply = false);
void showMix(Editor &e);
