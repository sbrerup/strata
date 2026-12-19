#include "parts.h"

void partChecks() {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Parts check failed: ") + why);
    };
    auto stone = block("stone"), gold = block("gold_block");
    for (int axis = 0; axis < 6; ++axis) {
        World w;
        auto step = dirs[axis];
        for (int i = 0; i < 5; ++i)
            w.put(glm::abs(step) * i, stone);
        auto source = w.bounds();
        w.put(step * 21, gold);
        w.begin("Stack");
        stackCopies(w, source, axis, 3, 0);
        w.commit();
        check(w.selection && w.selection->volume() == 20 && w.selection->has(source.lo + step * 15),
              "stack selects exact extent in six directions");
        check(!w.selection->has(step * 21), "unrelated blocks remain outside selection");
        w.undo();
        check(w.count == 6 && w.get(step * 21) == gold, "stack undo");
        w.undo(true);
        check(w.count == 21, "stack redo");
    }

    World facade;
    const Box source({-1, 0, 0}, {1, 2, 0});
    source.each([&](Pos p) {
        if (p != Pos(0, 1, 0))
            facade.put(p, stone);
    });
    facade.begin("Link twelve bays");
    stackCopies(facade, source, 0, 11, 1, "Bay");
    facade.commit();
    check(facade.parts.size() == 1 && facade.count == 96 && facade.parts.first().copies.size() == 11,
          "linked stack");
    check(facade.selection->size().x == 47 && !compareCopies(facade, facade.parts.first()).total(),
          "exact dimensions with gaps");
    facade.undo();
    check(facade.parts.empty() && facade.count == 8, "undo removes links with blocks");
    facade.undo(true);
    facade.begin("Detach one");
    facade.parts[0].copies.removeLast();
    facade.commit();
    check(facade.parts.first().copies.size() == 10, "detach");
    facade.undo();
    check(facade.parts.first().copies.size() == 11, "metadata-only undo");
    facade.undo(true);
    facade.begin("Window detail");
    facade.put({-1, 0, 0}, gold);
    facade.put({0, 1, 0}, block("glass"));
    facade.put({1, 2, 0}, 0);
    facade.commit();
    auto changes = compareCopies(facade, facade.parts.first());
    check(changes.added == 10 && changes.replaced == 10 && changes.removed == 10, "review counts");
    facade.begin("Refresh");
    updateCopies(facade, facade.parts.first());
    facade.commit();
    check(!compareCopies(facade, facade.parts.first()).total() && facade.get({39, 0, 0}) == gold &&
              facade.get({43, 0, 0}) == stone,
          "independent last bay");
    facade.undo();
    check(compareCopies(facade, facade.parts.first()).total() == 30, "refresh undo");
    facade.undo(true);
    auto area = *facade.selection;
    facade.begin("Rotate");
    transformParts(facade, area, Transform::Rotate);
    check(facade.parts[0].source.size() == Pos(1, 3, 3) && facade.parts[0].copies.first() == Pos(-1, 0, 4),
          "part bounds turn with the entire assembly");
    facade.cancel();
    facade.begin("Move");
    moveParts(facade, area, {0, 20, 0});
    check(facade.parts[0].source.lo.y == 20 && facade.parts[0].copies.last().y == 20, "part offsets");
    facade.cancel();
    auto reject = [&](auto fn) {
        bool rejected = false;
        facade.begin("Invalid");
        try {
            fn();
        } catch (const std::exception &) {
            rejected = true;
        }
        facade.cancel();
        check(rejected && facade.parts.size() == 1 && facade.count == 96, "invalid link rollback");
    };
    reject([&] { stackCopies(facade, source, 0, 1, 1, "Bay"); });
    reject([&] { moveParts(facade, source, {4, 0, 0}); });
    facade.begin("Turn source alone");
    transformParts(facade, source, Transform::Rotate);
    check(facade.parts[0].orientations.value(0) == 3 && facade.parts[0].occurrence(0).size() == source.size(),
          "independent source rotation rebases copies");
    facade.cancel();
    reject([&] { stackLayout({{29999999, 0, 0}, {30000000, 0, 0}}, 0, 1, 0); });
    World fence;
    fence.put({1, 0, 0}, block("oak_fence[east=true]"));
    fence.put({4, 0, 0}, block("oak_fence[west=true]"));
    fence.parts.append({"Fence", {{0, 0, 0}, {2, 0, 0}}, {{3, 0, 0}}});
    check(selectionBounds(fence) == Box({0, 0, 0}, {5, 0, 0}), "select all includes empty margins");
    check(!compareCopies(fence, fence.parts.first()).total() &&
              compareCopies(fence, fence.parts.first(), false).replaced == 1,
          "connection changes stay local");
    fence.put({4, 0, 0}, block("oak_fence[west=true,waterlogged=true]"));
    check(compareCopies(fence, fence.parts.first()).replaced == 1, "waterlogging is not a connection");
    fence.put({8, 0, 0}, gold);
    bool blocked = false;
    try {
        moveParts(fence, {{3, 0, 0}, {5, 0, 0}}, {3, 0, 0});
    } catch (const std::exception &) {
        blocked = true;
    }
    check(blocked, "protect surroundings of linked holes");
    QTemporaryDir tmp;
    for (auto ext : {"strata", "litematic", "bp"}) {
        auto file = tmp.filePath(QString("street.") + ext);
        writeFile(facade, file, facade.bounds());
        auto loaded = loadFile(file);
        check(loaded.count == facade.count && loaded.get({39, 0, 0}) == gold, "export actual blocks");
        check(QString(ext) == "strata" ? loaded.parts == facade.parts : loaded.parts.empty(),
              "named links belong only in the project");
    }
}
