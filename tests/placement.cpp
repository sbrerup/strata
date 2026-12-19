#include "editor.h"
#include "placement.h"
#include "planning.h"

void placementChecks(Editor &e) {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Placement check failed: " + name);
    };
    e.load(World{});
    auto &w = e.w;
    auto v = e.v;
    v->radius = 0;
    v->mirrorX = v->mirrorZ = false;
    v->connectBlocks = v->preservePaint = v->pairBlocks = true;
    auto put = [&](Pos p, Id id, bool paint = false) {
        v->setTool(paint ? Tool::Paint : id ? Tool::Build : Tool::Erase);
        w.begin("Brush");
        v->modify(p, id, paint);
        w.commit();
    };
    auto prop = [&](Pos p, QString key) { return stateDefaults(w.get(p)).value(key); };
    const auto stone = block("stone"), door = block("oak_door[facing=west,hinge=right]");
    Pos lower(0, 0, 0), upper(0, 1, 0);
    put(lower, door);
    check(w.count == 2 && prop(upper, "half") == "upper" && prop(upper, "hinge") == "right" &&
              prop(upper, "facing") == "west",
          "paired door");
    v->layer(0, true);
    put(lower, 0);
    check(w.count == 2, "cannot break pair above clip");
    v->layer(0, false);
    put(upper, 0);
    check(w.count == 0, "erase both halves from top");
    w.undo();
    check(w.count == 2, "undo restores both halves");
    w.undo();
    put(upper, stone);
    put(lower, door);
    check(w.count == 1 && w.get(upper) == stone, "no partial insertion on collision");
    put(upper, 0);
    v->layer(0, true);
    put(lower, door);
    check(!w.count, "no partial insertion at clip");
    v->layer(0, false);
    v->pairBlocks = false;
    put(lower, door);
    check(w.count == 1, "raw placement opt-out");
    put(lower, 0);
    v->pairBlocks = true;

    put(lower, block("red_bed[part=head,facing=east]"));
    Pos foot(-1, 0, 0);
    check(w.count == 2 && prop(foot, "part") == "foot" && prop(foot, "facing") == "east",
          "place from bed head");
    put(foot, 0);
    check(!w.count, "erase from foot");
    w.put(foot, stone);
    w.put(lower, block("red_bed[part=head,facing=east]"));
    put(lower, 0);
    check(w.count == 1 && w.get(foot) == stone, "never erase a mismatched neighbor");
    put(lower, block("oak_stairs[half=top,facing=west,waterlogged=true]"));
    put(lower, block("spruce_stairs"), true);
    check(prop(lower, "half") == "top" && prop(lower, "facing") == "west" &&
              prop(lower, "waterlogged") == "true",
          "paint preserves stairs");
    v->preservePaint = false;
    put(lower, block("oak_stairs"), true);
    check(w.get(lower) == block("oak_stairs"), "raw paint opt-out");
    v->preservePaint = true;

    e.load(World{});
    auto fence = block("oak_fence");
    v->setTool(Tool::Line);
    v->selected = fence;
    v->anchor = Pos(14, 0, 0);
    v->focus = Pos(16, 0, 0);
    v->finishShape();
    Pos middle(15, 0, 0), end(16, 0, 0);
    check(prop(middle, "west") == "true" && prop(middle, "east") == "true", "Line connects fences");
    w.selection = Box(end, end);
    e.selectionOp(2);
    check(!w.get(end) && prop(middle, "east") == "false", "remove across a chunk boundary");
    w.undo();
    check(w.get(end) && prop(middle, "east") == "true", "restore neighboring joints on undo");
    put(end, block("nether_brick_fence"));
    check(prop(middle, "east") == "false", "nether fence does not join wood");
    put(end, block("oak_fence_gate"));
    check(prop(middle, "east") == "true", "attach from side of gate");
    put(end, block("oak_fence_gate[facing=east]"));
    check(prop(middle, "east") == "false", "skip front of gate");
    put(end, block("oak_slab"));
    check(prop(middle, "east") == "false", "slab geometry, independent of client model");
    put(end, block("oak_slab[type=double]"));
    check(prop(middle, "east") == "true", "double slab supports a fence");
    check(supportsCenter(fence, false) && !supportsCenter(block("oak_slab"), false) &&
              supportsCenter(block("oak_slab"), true),
          "top and bottom center support");

    e.load(World{});
    w.selection = Box({0, 0, 0}, {2, 0, 0});
    v->selected = block("brick_wall");
    e.selectionOp(3);
    check(prop({1, 0, 0}, "west") == "low" && prop({1, 0, 0}, "up") == "false", "straight wall fill");
    put({1, 1, 0}, stone);
    check(prop({1, 0, 0}, "east") == "tall", "wall under full block");
    put({3, 0, 0}, block("copper_bars"));
    check(prop({2, 0, 0}, "east") == "low" && prop({3, 0, 0}, "west") == "true", "bars meet wall");
    Pattern p;
    p.size = Pos(1);
    p.blocks[{}] = block("glass_pane");
    e.apply("Paste", [&] { p.stamp(w, {4, 0, 0}); });
    check(prop({4, 0, 0}, "west") == "true" && prop({3, 0, 0}, "east") == "true", "stamped pane joins");
    v->connectBlocks = false;
    put({5, 0, 0}, block("glass_pane"));
    check(prop({5, 0, 0}, "west") == "false", "keep exact connections on request");
    v->connectBlocks = true;
    check(placementDefault(block("oak_leaves")) == block("oak_leaves[persistent=true]") &&
              placementDefault(block("flowering_azalea_leaves")) ==
                  block("flowering_azalea_leaves[persistent=true]") &&
              placementDefault(block("oak_leaves[persistent=false]")) ==
                  block("oak_leaves[persistent=false]") &&
              placementDefault(block("custom:oak_leaves")) == block("custom:oak_leaves") &&
              placementDefault(stone) == stone,
          "persistent defaults only for fresh vanilla leaves");

    auto review = [&](Box area, QString action, int rows) {
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto button = d->findChild<QPushButton *>(action);
            auto table = d->findChild<QTableWidget *>("exportChecksTable");
            if (button && button->isVisible() && button->isEnabled() && table && table->rowCount() == rows) {
                seen = true;
                button->click();
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        bool proceed = confirmExportStates(e, area);
        check(seen, "standalone export review · " + action);
        return proceed;
    };
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    Pos top(0, 2, 4), floor(0, 0, 4);
    e.setSelection(Box(top, top));
    check(review(*w.selection, "exportAnyway", 1) && w.selection == Box(top, top),
          "explicit override for partial door");
    check(!review(*w.selection, "extendCheckedSelection", 1) && w.selection == Box(top, top + dirs[3]),
          "include excluded partner and stop export");
    check(!review(*w.selection, "extendCheckedSelection", 1) && w.selection == Box(top, floor) &&
              confirmExportStates(e, *w.selection),
          "include excluded door support");
    w.put(floor, 0);
    v->layer(0, true);
    check(!review(w.bounds(), "jumpToIssue", 1) && w.selection == Box(top + dirs[3], top + dirs[3]) &&
              v->planeOrigin.y >= 1,
          "full export frames unsupported door and stops");
    v->layer(0, false);
    e.load(World{});
    for (int i = 0; i < 5; ++i)
        w.put({i, 0, 0}, block("oak_leaves[waterlogged=true]"));
    check(!review(w.bounds(), "persistLeaves", 5) && !checkBuild(w, w.bounds()).count &&
              prop(lower, "persistent") == "true" && prop(lower, "waterlogged") == "true",
          "persistent hedge repair preserves other states and requires fresh confirmation");
    w.undo();
    check(checkBuild(w, w.bounds()).count == 5, "undo hedge repair together");
    w.put({6, 0, 0}, block("custom:hedge"));
    check(review(w.bounds(), "exportAnyway", 6), "unverified states share the placement review");
    e.load(World{});
}
