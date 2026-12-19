#include "mix.h"

void mixChecks() {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Material mix check failed: " + name);
    };
    World w;
    Box roof({-32, 7, -16}, {31, 7, 15});
    const Id north = block("oak_stairs[facing=north,half=top,shape=outer_left]");
    const Id west = block("oak_stairs[facing=west,half=bottom,shape=straight]");
    roof.each([&](Pos p) { w.put(p, p.x < 0 ? north : west); });
    Pos outside(-33, 7, 0), gap(-3, 7, 5), chest(1, 7, 3), trim(2, 7, 3);
    w.put(outside, north);
    w.put(gap, 0);
    Tag data;
    data["id"] = QString("minecraft:chest");
    w.put(chest, block("chest"), &data);
    w.put(trim, block("spruce_log"));
    MaterialMix mix;
    mix.items[0] = block("oak_stairs");
    mix.items[8] = block("spruce_stairs");
    mix.weights[0] = 3;
    mix.weights[8] = 1;
    mix.source = block("oak_stairs");
    auto preview = runMix(w, roof, mix);
    check(preview.counts[0] + preview.counts[8] == 2045 && preview.counts[8] == preview.changed &&
              preview.changed > 400 && preview.changed < 620,
          "filtered weighted preview");
    check(w.revision == 0 && w.get(roof.hi) == west, "preview is read-only");
    w.begin("Mix");
    auto result = runMix(w, roof, mix, true);
    w.commit();
    check(result.counts == preview.counts && result.changed == preview.changed, "preview matches apply");
    check(!w.get(gap) && w.get(trim) == block("spruce_log") && w.get(outside) == north, "scope");
    auto mixed = w;
    w.visit(roof, [&](Pos p, Id id) {
        if (p != chest && p != trim)
            check(stateDefaults(id) == stateDefaults(p.x < 0 ? north : west), "compatible stair states");
    });
    w.undo();
    check(w.get(roof.lo) == north && w.get(roof.hi) == west && !w.revision, "single undo");
    w.begin("Two sections");
    runMix(w, Box({0, 7, -16}, roof.hi), mix, true);
    runMix(w, Box(roof.lo, {-1, 7, 15}), mix, true);
    w.commit();
    mixed.visit(roof, [&](Pos p, Id id) { check(w.get(p) == id, "repeat by absolute coordinate"); });

    w.undo();
    mix.seed++;
    w.begin("New seed");
    runMix(w, roof, mix, true);
    w.commit();
    int differences = 0;
    mixed.visit(roof, [&](Pos p, Id id) { differences += w.get(p) != id; });
    check(differences > 0, "new seed changes pattern");
    mix.source = 0;
    mix.weights[0] = 0;
    w.begin("One material");
    auto all = runMix(w, roof, mix, true);
    w.commit();
    check(all.protectedCells == 1 && all.counts[8] == 2046 && w.get(chest) == block("chest") &&
              w.tile(chest) && w.tile(chest)->text("id") == "minecraft:chest",
          "block entities protected");
    mix.weights[8] = 0;
    bool rejected = false;
    try {
        runMix(w, roof, mix);
    } catch (const std::exception &) {
        rejected = true;
    }
    check(rejected, "empty distribution");

    World pairs;
    pairs.put({1, 0, 0}, block("oak_door"));
    pairs.put({1, 1, 0}, block("oak_door[half=upper]"));
    pairs.put({2, 0, 0}, block("red_bed"));
    pairs.put({2, 0, -1}, block("red_bed[part=head]"));
    pairs.put({3, 0, 0}, block("sunflower"));
    pairs.put({3, 1, 0}, block("sunflower[half=upper]"));
    pairs.put({4, 0, 0}, block("chest[type=left]"));
    pairs.put({5, 0, 0}, block("chest[type=right]"));
    pairs.put({6, 0, 0}, north);
    auto original = pairs;
    MaterialMix safe;
    safe.items[0] = block("spruce_stairs");
    safe.weights[0] = 1;
    safe.items[1] = block("birch_door"); // Inactive paired slots do not block a mix.
    auto scope = pairs.bounds();
    auto estimate = runMix(pairs, scope, safe);
    auto applied = runMix(pairs, scope, safe, true);
    check(estimate.protectedCells == 8 && applied.protectedCells == 8 && applied.changed == 1 &&
              applied.counts[0] == 1 && stateDefaults(pairs.get({6, 0, 0})) == stateDefaults(north),
          "skip paired sources and keep stairs eligible");
    original.visit(scope, [&](Pos p, Id id) {
        if (id != north)
            check(pairs.get(p) == id, "both halves remain intact");
    });
    safe.source = block("oak_door");
    auto partial = runMix(pairs, {{1, 1, 0}, {3, 1, 0}}, safe, true);
    check(partial.protectedCells == 1 && !partial.changed, "one half selected with a source filter");
    safe.source = 0;
    safe.items[0] = block("stone");
    safe.weights[1] = 1;
    for (auto target : {"birch_door", "red_bed[part=head]", "sunflower", "chest[type=right]"}) {
        safe.items[1] = block(target);
        for (bool apply : {false, true}) {
            bool blocked = false;
            try {
                runMix(pairs, scope, safe, apply);
            } catch (const std::exception &) {
                blocked = true;
            }
            check(blocked && base(nameOf(pairs.get({6, 0, 0}))) == "minecraft:spruce_stairs",
                  "reject paired targets before any writes");
        }
    }
}
