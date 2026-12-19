#pragma once
#include "blocks.h"

// Local, axis-aligned volumes shared by movement, placement and aiming.
// A fence or wall can extend half a cell above its owner.
const std::vector<BlockBox> &playerCollision(Id id);

struct Aim {
    Pos cell{}, normal{};
    V3 point{};
    BlockBox surface{};
    Id id = 0;
    bool valid = false;
};
// Intersect the actual stepped/partial surface. On a hit, shorten the ray
// so another cell (or another piece of a stair) can only win if nearer.
bool aimAtBlock(Assets &assets, V3 origin, V3 direction, Pos cell, Id id, float &reach, Aim &hit);

struct Player {
    using Lookup = std::function<Id(Pos)>;
    V3 feet{}, velocity{};
    bool flying = true, grounded = false, crouching = false;
    std::optional<int> floorY;

    V3 eye() const { return feet + V3(0, crouching ? 1.27f : 1.62f, 0); }
    bool overlaps(Pos p, Id id) const;
    bool recover(const Lookup &at);
    // wish is a world-space horizontal input vector. In flight, jump/sneak control height.
    void step(float seconds, V3 wish, bool jump, bool sneak, bool sprint, const Lookup &at);
};
