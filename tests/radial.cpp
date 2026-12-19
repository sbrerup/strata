#include "radial.h"
#include "parts.h"

void radialChecks() {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Radial check failed: " + name);
    };
    auto rejected = [&](auto fn, QString name) {
        try {
            fn();
        } catch (const std::exception &) {
            return;
        }
        check(false, name);
    };
    World w;
    const auto wood = block("oak_log[axis=x]"), sail = block("white_wool"), stone = block("stone");
    Pos tip(2, 0, 0);
    w.put({1, 0, 0}, wood);
    w.put(tip, sail);
    w.selection = w.bounds();
    RadialOptions front{*w.selection, {}, 2, 4};
    auto plan = radialPlan(w, front);
    check(plan.originals == 2 && plan.writes.size() == 6 && !plan.collisions, "front preview");
    check(w.count == 2 && w.history.empty(), "preview does not mutate world");
    w.begin("Windmill");
    plan.stamp(w);
    w.commit();
    check(w.count == 8 && w.get({0, 2, 0}) == sail && w.get({0, -2, 0}) == sail &&
              w.get({-2, 0, 0}) == sail && w.get(tip) == sail,
          "four arms");
    check(stateDefaults(w.get({0, 1, 0})).value("axis") == "y" && w.get({-1, 0, 0}) == wood,
          "logs follow arms");
    check(w.selection == Box({-2, -2, 0}, {2, 2, 0}), "expanded selection");
    w.undo();
    check(w.count == 2 && w.selection == front.source, "one undo restores source");
    w.put({0, 2, 0}, stone);
    auto collision = radialPlan(w, front);
    check(collision.collisions == 1 && collision.firstCollision == Pos(0, 2, 0), "count collisions");
    rejected([&] { collision.stamp(w); }, "collision requires consent");
    check(w.count == 3 && w.get({0, 2, 0}) == stone, "no partial writes");
    collision.stamp(w, true);
    check(w.get({0, 2, 0}) == sail, "explicit overwrite");
    check(radialPlan(w, front).writes.empty(), "matching cells are shared");
    front.clipY = 1;
    rejected([&] { radialPlan(w, front); }, "respect clip");

    World roof;
    auto stairs = block("oak_stairs");
    roof.put(tip, stairs);
    RadialOptions top{roof.bounds()};
    radialPlan(roof, top).stamp(roof);
    check(stateDefaults(roof.get({0, 0, 2})).value("facing") == "east" &&
              stateDefaults(roof.get({-2, 0, 0})).value("facing") == "south" &&
              stateDefaults(roof.get({0, 0, -2})).value("facing") == "west",
          "horizontal stair directions");
    top.axis = 2;
    rejected([&] { radialPlan(roof, top); }, "unsupported vertical directional block");

    World side;
    side.put({3, 1, 0}, block("oak_log"));
    RadialOptions right{side.bounds(), {}, 0, 4};
    radialPlan(side, right).stamp(side);
    check(stateDefaults(side.get({3, 0, 1})).value("axis") == "z", "side plane log axis");

    World detail;
    detail.put({3, 1, 0}, stone);
    RadialOptions half{detail.bounds(), {1, 0, 0}, 2, 2};
    radialPlan(detail, half).stamp(detail);
    check(detail.get({-2, -1, 0}) == stone, "half-coordinate pivot");
    half.total = 4;
    rejected([&] { radialPlan(detail, half); }, "reject between-cell results");
    half.pivotTwice = {1, 1, 0};
    radialPlan(detail, half).stamp(detail);
    check(detail.get({0, 3, 0}) == stone, "quarter turn with two half coordinates");
    half.pivotTwice = {-60000000, 0, 0};
    rejected([&] { radialPlan(detail, half); }, "world limits");

    World overlap;
    overlap.put({1, 0, 0}, stone);
    overlap.put({-1, 0, 0}, sail);
    rejected([&] { radialPlan(overlap, {overlap.bounds()}); }, "protect original on conflicting overlap");
    overlap.put({-1, 0, 0}, stone);
    auto shared = radialPlan(overlap, {overlap.bounds()});
    check(shared.writes.size() == 2 && shared.shared == 4, "deduplicate shared arm cells");

    World court;
    Id window = block("glass_pane"), trim = block("gold_block");
    Box wing({3, 0, -1}, {6, 3, 1});
    wing.each([&](Pos p) { court.put(p, p == Pos(4, 2, 0) ? window : stone); });
    Tag stand;
    stand["id"] = QString("minecraft:armor_stand");
    auto &pos = stand["Pos"] = Tag::array(6);
    pos.list = {Tag::dbl(3.5), Tag::dbl(2.), Tag::dbl(.5)};
    court.entities.list.push_back(stand);
    RadialOptions wings{wing, {}};
    wings.linked = true;
    court.begin("Create linked courtyard");
    radialPlan(court, wings).stamp(court);
    court.commit();
    auto &part = court.parts[0];
    check(part.orientations.size() == 3 && court.entities.list.size() == 4 &&
              !compareCopies(court, part).total(),
          "four furnished wings");
    auto corner = part.copies.first();
    part.overrides[0].append(Box({}, {}));
    court.put(corner, trim);
    court.put({5, 2, 0}, window);
    court.entities.list[0]["CustomName"] = QString("Sentinel");
    auto review = compareCopies(court, part);
    check(review.total() == 6 && review.objects == 3, "widen one window and rename stand in all wings");
    court.begin("Revise courtyard");
    updateCopies(court, part);
    court.commit();
    court.undo();
    check(compareCopies(court, court.parts[0]).total() == 6, "courtyard undo");
    court.undo(true);
    auto again = loadProjectBytes(projectBytes(court));
    check(again.get(corner) == trim && again.entities.list.size() == 4 &&
              !compareCopies(again, again.parts[0]).total(),
          "oriented exceptions and furnishings after reopening");
}
