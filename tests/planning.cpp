#include "planning.h"

namespace {
void require(bool ok, const char *description) {
    if (!ok)
        fail(QString("Planning check failed: ") + description);
}
} // namespace

void planningChecks() {
    World w;
    auto put = [&](int x, int y, const QString &name) { w.put({x, y, 0}, block(name)); };
    put(0, -1, "stone");
    put(0, 0, "oak_door");
    put(0, 1, "oak_door[half=upper]");
    put(1, 0, "oak_slab[type=double]");
    put(2, 0, "red_bed[facing=east]");
    put(3, 0, "red_bed[facing=east,part=head]");
    put(4, 0, "oak_sign");
    put(4, -1, "stone");
    put(5, 0, "oak_wall_sign[facing=north]");
    w.put({5, 0, 1}, block("stone"));
    put(6, 0, "torch");
    put(6, -1, "stone");
    put(7, 0, "wall_torch[facing=north]");
    w.put({7, 0, 1}, block("stone"));
    put(8, 0, "snow[layers=5]");
    put(9, 0, "candle[candles=3]");
    put(10, -1, "farmland");
    put(10, 0, "wheat[age=7]");
    put(11, 0, "water");
    put(12, 0, "potted_poppy");
    put(13, 0, "spruce_slab[waterlogged=true]");
    auto plan = planMaterials(w, w.bounds());
    auto qty = [&](const QString &name) { return plan.inventory.value("minecraft:" + name); };
    require(qty("oak_door") == 1 && qty("red_bed") == 1 && qty("oak_slab") == 2, "pairs and doubles");
    require(plan.blocks.value("minecraft:oak_door") == 2 && plan.blocks.value("minecraft:oak_slab") == 1,
            "cell count remains available");
    require(qty("oak_sign") == 2 && qty("torch") == 2, "wall and standing variants share items");
    require(stackLimit("minecraft:oak_sign") == 16 && stackLimit("minecraft:red_bed") == 1 &&
                stackLimit("minecraft:oak_slab") == 64,
            "item stack limits");
    require(qty("snow") == 5 && qty("candle") == 3 && qty("poppy") == 1 && qty("flower_pot") == 1,
            "multiple placement items");
    require(qty("wheat_seeds") == 1 && qty("dirt") == 1 && !qty("water") && plan.actions.size() == 3,
            "crop, soil, water and waterlogging");
    const Box upper({0, 1, 0}, {0, 1, 0});
    require(planMaterials(w, upper).inventory.empty(), "count pairs on placement layer");
    require(!checkBuild(w, upper).count, "paired block lookup outside selection");
    require(!checkBuild(w, w.bounds()).count, "valid sample");
    auto isolated = [&](Box area) { return checkBuild(w, area, false, CheckScope::Standalone); };
    require(isolated(upper).count == 1, "standalone upper half");
    require(isolated({{2, 0, 0}, {2, 0, 0}}).count == 1 && !isolated({{2, 0, 0}, {3, 0, 0}}).count,
            "bed requires both halves in the export");
    require(isolated({{7, 0, 0}, {7, 0, 0}}).count == 1, "wall torch needs its backing");

    put(0, 1, "oak_door[half=upper,hinge=right]");
    put(3, 0, "air");
    require(checkBuild(w, upper).count == 1 && checkBuild(w, w.bounds()).count == 3,
            "mismatched and missing partners");
    put(15, 0, "lantern");
    put(16, 0, "lantern[hanging=true]");
    put(16, 1, "stone");
    const Box lights({15, 0, 0}, {16, 0, 0});
    auto report = checkBuild(w, lights);
    require(report.checked == 2 && report.count == 1 && report.issues.first().pos == Pos(15, 0, 0),
            "lantern supports");
    put(15, -1, "oak_slab[type=bottom]");
    require(checkBuild(w, lights).count == 1, "low slab does not support a lantern");
    put(15, -1, "oak_slab[type=top]");
    require(!checkBuild(w, lights).count, "high slab supports a lantern");
    require(!checkBuild(w, w.bounds(), true).count, "states-only mode skips placement");

    put(17, 0, "spruce_brick");
    put(18, 0, "oak_log[axis=banana]");
    put(19, 0, "stone[invalid=yes]");
    put(20, 0, "mod:oak_door");
    auto unresolved = checkBuild(w, w.bounds(), true);
    require(unresolved.count == 4 && unresolved.issues.size() == 4, "unverified export states");
    require(planMaterials(w, {{17, 0, 0}, {20, 0, 0}}).inventory.empty(),
            "no invented items for unknown states");
    require(!checkBuild(w, lights, true).count, "export warnings respect selected bounds");

    w = loadFile(":/examples/Gabled Cottage.strata");
    const Pos cottageTop(0, 2, 4), floor(0, 0, 4);
    const Box top(cottageTop, cottageTop);
    require(!isolated(w.bounds()).count && !checkBuild(w, top).count, "whole cottage and contextual floor");
    auto partial = isolated(top);
    require(partial.count == 1 && partial.issues.first().excludedNeighbor == Pos(0, 1, 4) &&
                partial.issues.first().reason.contains("lower"),
            "standalone cottage upper door");
    w.put(floor, 0);
    auto missing = isolated(w.bounds());
    require(missing.count == 1 && missing.issues.first().pos == Pos(0, 1, 4) &&
                missing.issues.first().reason.contains("sturdy"),
            "cottage floor removal");
    auto site = [&](Pos p) { return p == floor ? block("stone") : w.get(p); };
    require(!checkBuild(w, w.bounds(), false, CheckScope::Contextual, site).count &&
                checkBuild(w, w.bounds(), false, CheckScope::Standalone, site).count == 1,
            "proposed site support does not leak into standalone exports");
    w.put(floor, block("oak_fence"));
    require(isolated(w.bounds()).count == 1, "door needs more than a center post");
    w.put(floor, block("oak_slab"));
    require(isolated(w.bounds()).count == 1, "door over a low slab");
    w.put(floor, block("oak_slab[type=top]"));
    require(!isolated(w.bounds()).count, "door on a full upper face");

    w = {};
    put(0, 0, "chest[type=left]");
    put(1, 0, "chest[type=right]");
    require(!isolated(w.bounds()).count && isolated({{1, 0, 0}, {1, 0, 0}}).count == 1,
            "double chest requires a matching side");
    put(1, 0, "chest[type=right,facing=south]");
    require(isolated(w.bounds()).count == 2, "double chest orientations");

    w = {};
    for (int i = 1; i <= 5; ++i)
        put(i, 0, "oak_leaves");
    require(isolated(w.bounds()).count == 5, "isolated hedge");
    put(0, 0, "stripped_warped_stem");
    put(2, 0, "azalea_leaves[persistent=true]");
    put(6, 0, "red_poplar_leaves");
    put(7, 0, "oak_leaves[distance=1]");
    auto hedge = isolated(w.bounds());
    require(hedge.count == 1 && hedge.issues.first().decay && hedge.issues.first().pos == Pos(7, 0, 0),
            "six face steps reach a log even across persistent leaves, regardless of stale distance");
    const Box leaf({6, 0, 0}, {6, 0, 0});
    require(!checkBuild(w, leaf).count && isolated(leaf).count == 1,
            "standalone hedge cannot borrow logs from outside");
    put(4, 0, "air");
    require(isolated(w.bounds()).count == 3, "a gap interrupts the leaf chain");
    put(4, 0, "mushroom_stem");
    require(isolated(w.bounds()).count == 3, "non-log stems do not prevent decay");

    w = {};
    for (int i = 0; i < 501; ++i)
        put(i, 0, "lantern");
    auto page = isolated(w.bounds());
    auto last = checkBuild(w, w.bounds(), false, CheckScope::Standalone, {}, 500);
    require(page.count == 501 && page.issues.size() == 500 && last.issues.size() == 1,
            "all flagged cells available through pages");
    for (const auto &issue : page.issues)
        require(issue.pos != last.issues.front().pos, "issue pages do not overlap");

    World surveyed, proposal;
    surveyed.put({1, 1, 1}, block("stone"));
    surveyed.put({1, 2, 1}, block("lantern"));
    surveyed.put({10, 2, 1}, block("lantern")); // Existing unrelated issue
    proposal.intent.mark({{1, 1, 1}, {1, 1, 1}}, true);
    bool stopped = false;
    try {
        validateSurveySupports(surveyed, proposal, {Box({1, 2, 1}, {1, 2, 1})});
    } catch (const std::exception &ex) {
        stopped = QString(ex.what()).contains("Protected site block");
    }
    require(stopped, "excavation cannot indirectly break protected lantern");
    proposal.put({1, 1, 1}, block("bricks"));
    validateSurveySupports(surveyed, proposal, {});
    proposal.intent.mark({{1, 1, 1}, {1, 2, 1}}, true);
    proposal.put({1, 1, 1}, 0);
    validateSurveySupports(surveyed, proposal, {});

    // Java 26.3 survival controls. The edit crosses a section boundary and
    // the detail itself is absent from the exported one-cell package.
    const Pos support(15, 15, 15), detail(15, 16, 15);
    for (QString name : {"oak_sign", "rail", "redstone_wire", "white_carpet", "lantern", "flower_pot"}) {
        World ground, patch;
        ground.put(support, block("stone"));
        ground.put(detail, block(name));
        patch.begin("Clear support");
        patch.intent.mark({support, support}, true);
        SiteEditScope scope;
        scope.sections.insert(section(support));
        auto failure = [&](const SiteEditScope *filter) {
            try {
                validateSurveySupports(ground, patch, {Box(detail, detail)}, filter);
            } catch (const SupportFailure &problem) {
                require(problem.detail == detail && problem.edit == support, "both site coordinates");
                return true;
            }
            return false;
        };
        bool unsafe = name != "flower_pot";
        require(failure(&scope) == unsafe && failure(nullptr) == unsafe,
                "incremental and full support checks");
        patch.put(support, block("bricks"));
        require(!failure(&scope) && !failure(nullptr), "replacement preserves support");
    }
    w = {};
    put(0, 0, "redstone_wire");
    put(0, -1, "hopper");
    put(1, 0, "white_carpet");
    put(1, -1, "water");
    put(2, 0, "rail[shape=ascending_east]");
    put(2, -1, "stone");
    put(3, 0, "stone");
    require(!isolated(w.bounds()).count, "wire, non-air carpet base and ascending rail supports");
    put(3, 0, "oak_slab[type=bottom]");
    require(isolated(w.bounds()).count == 1, "ascending rail needs raised end support");

    World grove, cut;
    grove.put({15, 15, 15}, block("oak_log"));
    grove.put({16, 15, 15}, block("oak_leaves[persistent=true]"));
    grove.put({16, 16, 15}, block("oak_leaves[persistent=true]"));
    grove.put({16, 16, 16}, block("oak_leaves"));
    cut.begin("Remove log");
    cut.intent.mark({support, support}, true);
    SiteEditScope diagonal;
    diagonal.sections.insert(section(support));
    bool decay = false;
    try {
        validateSurveySupports(grove, cut, {}, &diagonal);
    } catch (const SupportFailure &problem) {
        decay = problem.detail == Pos(16, 16, 16) && problem.edit == support;
    }
    require(decay, "trace leaf dependency through three section boundaries");
}
