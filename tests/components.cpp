#include "parts.h"
void componentChecks() {
    auto check = [](bool pass, QString reason) {
        if (!pass)
            fail("Component test failed · " + reason);
    };
    Pos size{4, 2, 3};
    auto stair = block("oak_stairs[facing=north,half=bottom,shape=outer_left]");
    for (int a = 0; a < 8; ++a)
        for (int b = 0; b < 8; ++b) {
            auto mid = size;
            if (b & 1)
                std::swap(mid.x, mid.z);
            int combined = composeOrientation(a, b);
            Box({}, size - 1).each([&](Pos p) {
                check(orientedLocal(orientedLocal(p, size, b), mid, a) == orientedLocal(p, size, combined),
                      "orientation composition");
            });
            check(orientedState(orientedState(stair, b), a) == orientedState(stair, combined),
                  "directional state");
        }
    World model;
    Part wing{"Wing", Box({}, size - 1), {{10, 0, 0}, {20, 0, 0}, {30, 0, 0}}};
    wing.orientations = {{0, 1}, {1, 4}, {2, 7}};
    wing.overrides[0].append(Box({}, {}));
    wing.pivotTwice = Pos(2, 0, 2);
    model.parts.append(wing);
    model.put({}, stair);
    model.put({10, 0, 0}, block("gold_block"));
    model.intent.mark({{1, 1, 1}, {1, 1, 1}}, true, "Niche");
    auto changes = compareCopies(model, wing);
    check(changes.total() == 6 && changes.perCopy == QList<int>({2, 2, 2}), "per-copy review");
    model.begin("Review");
    updateCopies(model, wing);
    model.commit();
    check(model.get({10, 0, 0}) == block("gold_block") && !compareCopies(model, wing).total(),
          "preserve exception");
    check(model.get({12, 0, 0}) == orientedState(stair, 1), "rotated stair");
    model.undo();
    check(model.count == 2 && model.intent.regions.size() == 1, "undo placement coverage");
    model.undo(true);
    model.extensions["Example"]["Value"] = 37;
    auto reopened = loadProjectBytes(projectBytes(model));
    check(reopened.parts == model.parts && reopened.extensions == model.extensions &&
              reopened.intent == model.intent,
          "project metadata");
    Pattern p;
    p.copy(reopened, selectionBounds(reopened), true);
    p.transform(Transform::MirrorZ);
    p.transform(Transform::Rotate);
    World scene;
    scene.begin("Insert");
    p.stamp(scene, {-25, 61, 0});
    scene.commit();
    check(scene.parts.first().uid == wing.uid && !compareCopies(scene, scene.parts.first()).total(),
          "identity through transformed insert");
    p.stamp(scene, {75, 61, 0});
    check(scene.parts.size() == 2 && scene.parts[0].uid != scene.parts[1].uid, "duplicate identity");
    auto detached = wing;
    detached.detach(0);
    check(detached.orientations.value(0) == 4 && detached.overrides.isEmpty(), "detach reindexes exceptions");
}
