#pragma once
#include "blocks.h"

// 'target' is the cell under the crosshair, 'normal' its outward face normal,
// 'hitPoint' the world-space contact. The lookup includes visible site blocks
// and any virtual ground. No world writes are made by the placement preview.
struct BuildPlacement {
    Pos p{};
    Id id = 0; // Zero on failure, with a reason for the player.
    QString issue;
};
// In the editor a design can float and pairing is optional. Its brush
// validates the final footprint, including any mirrored copies.
enum class PlacementRules { Play, Editor };
QString placementHint(Id id);
BuildPlacement planPlacement(Pos target, Pos normal, V3 hitPoint, V3 look, Id material,
                             const std::function<Id(Pos)> &visible,
                             PlacementRules rules = PlacementRules::Play);

// Run in the same edit as placing or removing a stair. Survey cells are
// considered for connections but only project cells may change shape.
bool isBuildStair(Id id);
void updateBuildStairs(World &w, Pos changed, const std::function<Id(Pos)> &visible);
