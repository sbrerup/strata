#pragma once
#include "world.h"

struct Editor;

// Coordinates are block centers, stored doubled to permit pivots between cells.
struct RadialOptions {
    Box source;
    Pos pivotTwice{};
    int axis = 1;
    int total = 4;
    int clipY = 30000000;
    bool linked = false;
    int sourceIndex = -1; // An explicit choice when named selections share bounds.
};

struct RadialPlan {
    Box extent;
    int originals = 0, collisions = 0, shared = 0;
    Pos firstCollision{};
    struct Cell {
        Pos pos;
        Id id;
    };
    std::vector<Cell> writes;
    Map<Tag> tiles;
    Tag entities = Tag::array();
    PlacementIntent intent;
    std::optional<Part> linked;
    int source = -1;
    void stamp(World &w, bool overwrite = false) const;
};

RadialPlan radialPlan(const World &w, const RadialOptions &options);
void showRadial(Editor &e);
