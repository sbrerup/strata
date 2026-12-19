#include "parts.h"
#include "planning.h"

void millChecks() {
    auto w = sample();
    auto expect = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Briarwind Mill check failed: ") + why);
    };
    expect(!checkBuild(w, w.bounds()).count, "build checks");
    expect(planMaterials(w, w.bounds()).inventory.value("minecraft:spruce_door") == 3, "door quantities");
    auto at = [&](Pos p) { return base(nameOf(w.get(p))); };
    for (Pos p : {Pos(-5, 6, 2), Pos(6, 6, 3), Pos(-5, 11, 1)}) {
        expect(at(p) == "minecraft:spruce_door" && w.get(p + dirs[3]), "doorway with floor");
        for (int i : {4, 5})
            for (int y : {0, 1})
                expect(!w.get(p + dirs[i] + Pos(0, y, 0)), "doorway clear on both sides");
    }
    for (int x = -5; x <= 6; x++)
        expect(w.get({x, 5, -2}) && !w.get({x, 6, -2}) && !w.get({x, 7, -2}), "ground-floor passage");
    for (Pos top : {Pos(-5, 18, -5), Pos(6, 12, -6)}) {
        for (Pos p = top; p.y >= 6; --p.y)
            expect(at(p) == "minecraft:ladder" && w.get(p + dirs[5]), "continuous backed ladder");
        auto landing = top + dirs[4];
        expect(w.get(landing + dirs[3]) && !w.get(landing) && !w.get(landing + dirs[2]), "clear landing");
    }
    w.visit(w.bounds(), [&](Pos p, Id id) {
        if (id == block("water"))
            for (int i : {0, 1, 3, 4, 5})
                expect(w.get(p + dirs[i]), "water contained");
    });
    validateParts(w.parts);
    expect(w.parts.size() == 3, "three named parts");
    for (const auto &part : w.parts) {
        Box extent;
        w.visit(part.source, [&](Pos p, Id) { extent.add(p); });
        expect(extent == part.source && extent.valid(), "part fits its blocks");
    }
}
