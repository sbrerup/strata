#pragma once
#include "blocks.h"

struct View;
struct Survey;
// The ordinary block atlas holds client and pack textures. Negative layers
// refer to per-scene decals, which can disappear again when a sign is edited.
struct Furnishings {
    static constexpr int width = 256, height = 64;
    struct Surface {
        Face face;
        bool bright = false, blend = false;
    };
    std::vector<Surface> surfaces;
    std::vector<QImage> decals;
    QStringList warnings;
};
bool specialBlock(Assets &assets, Id id, Model &model);
Furnishings buildFurnishings(const View &view);
Furnishings buildFurnishings(const World &design, Assets &assets, const Survey *site, Box area);
