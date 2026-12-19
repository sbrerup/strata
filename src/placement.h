#pragma once
#include "world.h"

// Choose placement-friendly states for fresh blocks, leaving sampled and imported states alone.
Id placementDefault(Id id);
bool supportsFace(Id id, Pos outward);
bool supportsCenter(Id id, bool underside);
bool solidSupport(Id id);
bool rigidTop(Id id);
bool autoConnects(Id id);
void updateConnectionsAt(World &w, Pos p);
void reconcileEditConnections(World &w, const struct Survey *survey, int ceiling = 30000000);
struct BlockPair {
    Pos offset{};
    Id other = 0;
};
BlockPair partner(Id id);
void previewConnections(Map<Id> &cells, const std::function<Id(Pos)> &visible);
