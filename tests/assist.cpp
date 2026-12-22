#include "assist.h"
#include "assistpanel.h"
#include "assistplanner.h"
#include "assistread.h"
#include "editor.h"
#include "parts.h"
#include "phases.h"
#include "planning.h"
#include "revisions.h"

void liveViewportChecks(Editor &);

namespace {
using Object = QJsonObject;
using Array = QJsonArray;
void expect(bool pass, QString step) {
    if (!pass)
        fail("Assist workflow: " + step);
}
template <typename Fn> void refuse(Fn fn, QString step) {
    try {
        fn();
    } catch (const std::runtime_error &) {
        return;
    }
    fail("Assist should refuse " + step);
}
void verifyDiff(const World &w, const assist::Preview &p) {
    auto full = compareDesigns(w, p.model);
    auto &r = p.report;
    expect(r["added"].toInteger() == full.added && r["removed"].toInteger() == full.removed &&
               r["replaced"].toInteger() == full.updated &&
               r["changedIntent"].toInteger() == full.changedIntent &&
               r["partsChanged"].toBool() == full.parts && r["objectsChanged"].toBool() == full.objects,
           "edit journal agrees with independent full revision comparison");
}
auto proposal(const World &w, QString prompt) {
    auto p = assist::preview(w, assist::localPlans(prompt, assist::context(w)).first().toObject());
    verifyDiff(w, p);
    return p;
}
void commit(World &w, const assist::Preview &p) {
    w.begin("Review");
    assist::accept(w, p);
    expect(w.commit(), "commit");
}
void roundTrip(const World &w) {
    QTemporaryDir dir;
    expect(dir.isValid(), "temporary directory");
    for (auto ext : {"strata", "litematic", "bp"}) {
        auto path = dir.filePath("test." + QString(ext));
        writeFile(w, path, deliveryBounds(w));
        auto loaded = loadFile(path);
        auto diff = compareDesigns(w, loaded);
        expect(!diff.added && !diff.removed && !diff.updated && !diff.objects,
               QString(ext) + " export parity");
        if (QString(ext) == "strata")
            expect(loaded.parts == w.parts && loaded.extensions == w.extensions, "native metadata");
    }
}
void renderChecks() {
    Assets assets;
    World model;
    Pos at(-17, 91, 33);
    Box cell(at, at);
    auto side = [&](Box area) { return assist::render(assets, model, area, "south", {160, 160}); };
    auto pick = [&](Box area, QPoint pixel, QString angle = "south") {
        QList<assist::RenderPick> picks{{pixel}};
        expect(assist::render(assets, model, area, angle, {160, 160}, nullptr, &picks).isNull(),
               "no image generated for pixel probes");
        return picks.first();
    };
    auto empty = side(cell);
    auto background = empty.pixel(0, 0);
    model.put(at, block("oak_slab[type=bottom]"));
    auto lower = side(cell);
    model.put(at, block("oak_slab[type=top]"));
    auto upper = side(cell);
    expect(pick(cell, {80, 40}).cell == at && !pick(cell, {80, 120}).cell,
           "sub-block surfaces leave empty pixels");
    expect(lower.pixel(80, 40) == background && lower.pixel(80, 120) != background &&
               upper.pixel(80, 40) != background && upper.pixel(80, 120) == background,
           "placed halves retain their sub-block offsets");
    model.put(at, block("stone"));
    for (int i = 0; i < assist::elevations.size(); ++i) {
        auto hit = pick(cell, {80, 80}, assist::elevations.at(i));
        expect(hit.cell == at && glm::length(hit.normal - V3(dirs[i])) < .001f,
               "each elevation selects the visible face");
    }
    model.put(at + Pos(1, 0, 0), block("stone"));
    auto wall = side({at, at + Pos(1, 0, 0)});
    for (int x = 16; x < 144; ++x)
        expect(wall.pixel(x, 80) != background, "no seam between adjacent blocks");
    model.put(at + Pos(0, 0, 1), block("stone"));
    auto pair = Box(at, at + Pos(0, 0, 1));
    expect(side(pair) == side(cell), "occluded blocks do not bleed through opaque faces");
    expect(pick(pair, {80, 80}).cell == pair.hi && pick(pair, {80, 80}, "north").cell == at,
           "pick the nearer of two occluding surfaces");
    model.put(at + Pos(0, 0, 1), block("glass"));
    auto through = side(pair);
    model.put(at, 0);
    expect(side(pair) != through, "glass preserves visible geometry behind it");
    expect(side(cell) == empty, "clipping hides neighboring geometry");
    model.put(at, block("stone"));
    const auto &glass = assets.get(block("glass"));
    auto coat = [&](int alpha) {
        for (auto &face : glass.faces)
            assets.textures.at(face.texture).fill(QColor(160, 170, 180, alpha));
    };
    coat(0);
    expect(pick(pair, {80, 80}).cell == at, "transparent texels allow selecting the surface behind");
    coat(120);
    expect(pick(pair, {80, 80}).cell == pair.hi, "visible glass texels select the glass");
    // Agent hosts can lack a client JAR. Keep the two roof options and
    // material families distinguishable with just the built-in renderer.
    Assets fallback;
    if (fallback.jar)
        zip_close(std::exchange(fallback.jar, nullptr));
    auto sample = [&](const char *id) {
        model.put(at, block(id));
        QStringList warnings;
        auto image = assist::render(fallback, model, cell, "top", {64, 64}, &warnings);
        expect(warnings.join(" ").contains("No client assets"), "fallback preview is identified");
        return image.pixelColor(32, 32);
    };
    auto oak = sample("oak_planks"), spruce = sample("spruce_planks"), stone = sample("stone");
    auto copper = sample("oxidized_cut_copper"), red = sample("red_concrete");
    expect(oak.lightness() > spruce.lightness() && oak.red() > oak.blue() && stone.saturation() < 45 &&
               copper.green() > copper.red() && red.red() > red.blue() * 2,
           "wood, stone, copper and dye colors without game assets");
}
void catalogChecks() {
    int drawings = 0, materials = 0;
    for (const auto &name : blockRegistry().keys()) {
        const auto info = assist::lookupBlocks({{"query", name}});
        expect(info["id"] == name, "exact lookup for " + name);
        auto point =
            Object{{"op", "draw"}, {"block", "minecraft:" + name}, {"points", Array{Array{1, 2, 3}}}};
        World baseWorld;
        if (name == "air")
            baseWorld.put({1, 2, 3}, block("stone"));
        auto propose = [&] { return assist::preview(baseWorld, {{"steps", Array{point}}}); };
        if (!info["draw"].toBool()) {
            expect(!info["material"].toBool(), "cannot substitute a disallowed block");
            refuse(propose, "non-drawing block " + name);
            continue;
        }
        ++drawings;
        materials += info["material"].toBool();
        const auto draft = propose();
        expect(base(nameOf(draft.model.get({1, 2, 3}))) == "minecraft:" + name,
               "draw using advertised ID " + name);
    }
    expect(drawings == 873 && materials == 555, "review changes to the agent block catalog");
}
void comparisonChecks() {
    World empty;
    auto other = empty;
    other.intent.mark({{-30, 2, 1}, {800, 2, 1}}, true);
    auto masks = assist::designDiff(empty, other);
    expect(!masks["same_design"].toBool() && masks["changedIntent"].toInt() == 831 &&
               masks["extent"].toArray() == assist::bounds(other.intent.bounds()) &&
               masks["transitions"].toArray().isEmpty(),
           "compare clear cells beyond the sample limit");
    other = empty;
    other.entities.list.emplace_back();
    auto objects = assist::designDiff(empty, other);
    expect(!objects["same_design"].toBool() && objects["objectsChanged"].toBool(),
           "objects alone change a design");
    Tag chest;
    chest["id"] = QString("minecraft:chest");
    World before;
    before.put({}, block("chest"), &chest);
    auto after = before;
    chest["x"] = 0;
    after.put({}, block("chest"), &chest);
    expect(assist::designDiff(before, after)["same_design"].toBool(), "normalized tile coordinates");
    chest["CustomName"] = QString("Private contents");
    after.put({}, block("chest"), &chest);
    auto tiles = assist::designDiff(before, after);
    expect(!tiles["same_design"].toBool() && tiles["data_only"].toInt() == 1 &&
               tiles["replaced"].toInt() == 1 && !QJsonDocument(tiles).toJson().contains("Private"),
           "compare changed block data without exposing contents");
    auto project = loadFile(":/examples/Gabled Cottage.strata");
    auto replay = project;
    replay.parts[0].uid = "another";
    replay.parts[0].copyIds[3] = "different";
    replay.title = "Renamed";
    auto ids = assist::designDiff(project, replay);
    expect(ids["same_design"].toBool() && ids["metadataChanged"].toBool() && ids["partIdsChanged"].toBool() &&
               !ids["partsChanged"].toBool(),
           "part identity separate from layout");
    replay.parts[0].overrides[3].append(Box({}, {}));
    auto links = assist::designDiff(project, replay);
    expect(!links["same_design"].toBool() && links["partsChanged"].toBool(),
           "copy exceptions alone change a design");
}
void linkedConnectionChecks() {
    World yard;
    Object fence{
        {"op", "draw"}, {"name", "Fence"}, {"block", "oak_fence"}, {"points", Array{Array{0, 0, 0}}}};
    Object copy{
        {"op", "copy"}, {"part", "Fence"}, {"offset", Array{4, 0, 0}}, {"linked", true}, {"count", 2}};
    Object neighbor{{"op", "draw"}, {"block", "stone"}, {"points", Array{Array{1, 0, 0}}}};
    commit(yard, assist::preview(yard, {{"steps", Array{fence, copy, neighbor}}}));
    auto part = yard.parts.first();
    expect(stateDefaults(yard.get({}))["east"] == "true" &&
               stateDefaults(yard.get({4, 0, 0}))["east"] == "false" && !compareCopies(yard, part).total() &&
               compareCopies(yard, part, false).total() == 2,
           "only the source fence connects to its neighbor");
    const Id wet = block("oak_fence[waterlogged=true]");
    yard.put({8, 0, 0}, wet);
    Object replace{{"op", "replace"}, {"from", "oak_fence"}, {"to", "spruce_fence"}};
    Object draw{
        {"op", "draw"}, {"block", "spruce_fence"}, {"overwrite", true}, {"points", Array{Array{0, 0, 0}}}};
    for (auto step : {draw, replace}) {
        step["part"] = "Fence";
        step["linked"] = true;
        auto draft = assist::preview(yard, {{"steps", Array{step}}});
        verifyDiff(yard, draft);
        auto report = draft.report["milestones"].toArray().first().toObject();
        const auto &after = draft.model;
        expect(report["linked"].toInt() == 1 && report["skipped"].toInt() == 1 &&
                   base(nameOf(after.get({4, 0, 0}))) == "minecraft:spruce_fence" &&
                   stateDefaults(after.get({4, 0, 0}))["east"] == "false" &&
                   stateDefaults(after.get({}))["east"] == "true" && after.get({8, 0, 0}) == wet &&
                   compareCopies(after, part).total() == 1,
               "match local fence connections and preserve hand-edited waterlogging");
    }
}
void detailChecks() {
    auto shop = loadFile(":/examples/Furnished Shop.strata");
    const Pos label(13, 62, 3), chest(13, 62, 5);
    auto sign = *shop.tile(label);
    auto &front = sign["front_text"]["messages"] = Tag::array(10);
    for (auto line : {"West gate", "Upstairs", "", ""}) {
        Tag message;
        message["text"] = QString(line);
        message["color"] = QString("gold");
        message["bold"] = Tag::scalar(1, 1);
        front.list.push_back(message);
    }
    sign["is_waxed"] = Tag::scalar(1, 1);
    shop.put(label, shop.get(label), &sign);
    auto stock = *shop.tile(chest);
    auto &stack = stock["Items"].list[0];
    stack["components"]["minecraft:custom_name"] = QString("Prize");
    auto other = stack;
    other["Slot"] = 2;
    other["id"] = QString("minecraft:emerald");
    stock["Items"].list.push_back(other);
    shop.put(chest, shop.get(chest), &stock);

    Object line{{"op", "detail"}, {"at", assist::point(label)}, {"line", 1}, {"text", "East gate"}};
    Object second{
        {"op", "detail"}, {"at", assist::point(label)}, {"side", "back"}, {"line", 3}, {"text", "Welcome"}};
    Object restock{
        {"op", "detail"}, {"at", assist::point(chest)}, {"slot", 8}, {"item", "diamond"}, {"quantity", 24}};
    Object plan{{"steps", Array{line, restock, second}}};
    auto draft = assist::preview(shop, plan);
    verifyDiff(shop, draft);
    expect(draft.report["replaced"].toInt() == 2 && draft.report["data_only"].toInt() == 2 &&
               draft.report["requiredItems"].toObject().isEmpty() &&
               draft.report["removedItems"].toObject().isEmpty(),
           "count the two data records, not three steps or building materials");
    auto expectedSign = sign;
    expectedSign["front_text"]["messages"].list[0]["text"] = QString("East gate");
    expectedSign["back_text"]["messages"].list[2] = QString("Welcome");
    auto expectedStock = stock;
    expectedStock["Items"].list[0]["count"] = 24;
    expect(*draft.model.tile(label) == expectedSign && *draft.model.tile(chest) == expectedStock &&
               shop.entities == draft.model.entities && *shop.tile(label) == sign &&
               *shop.tile(chest) == stock,
           "preserve all formatting, other slots, custom stack data, objects and original data");
    const auto crews = auditPhases(draft.model, readPhases(draft.model));
    auto csv = crewInventory(crews);
    expect(csv.contains("East gate") && csv.contains("Welcome") && csv.contains("Prize") == false &&
               csv.contains("minecraft:emerald"),
           "updated furnishing tasks without raw item component data");
    roundTrip(draft.model);
    auto rejectData = [&](Pos p, const Tag &data) {
        auto changed = shop;
        changed.put(p, changed.get(p), &data);
        refuse([&] { assist::preview(changed, plan); }, "unsafe detail data");
    };
    auto unsafe = sign;
    unsafe["front_text"]["messages"].list[0]["click_event"]["action"] = QString("open_url");
    rejectData(label, unsafe);
    unsafe = sign;
    unsafe["front_text"]["filtered_messages"] = Tag::array(8);
    rejectData(label, unsafe);
    unsafe = stock;
    unsafe["LootTable"] = QString("loot");
    rejectData(chest, unsafe);
    unsafe = stock;
    unsafe["Items"].list[1]["Slot"] = 8;
    rejectData(chest, unsafe);
    unsafe = stock;
    unsafe["Items"].list[0]["components"]["minecraft:max_stack_size"] = 2;
    rejectData(chest, unsafe);
    Object erase{{"op", "draw"}, {"block", "air"}, {"points", Array{assist::point(label)}}};
    refuse([&] { assist::preview(shop, {{"steps", Array{line, erase}}}); }, "erasing a reviewed detail");
    refuse([&] { assist::decodePlanText(R"({"plans":[{"steps":[{"op":"detail"}]}]})"); },
           "a model request for a local-only operation");
}
void drawingChecks() {
    linkedConnectionChecks();
    // Exercise every horizontal orientation on non-square parts that straddle
    // section boundaries. The native Parts inspector is the independent judge.
    for (int mirror = 0; mirror <= 2; ++mirror)
        for (int turns = 0; turns < 4; ++turns) {
            Object pattern{{"op", "pattern"},
                           {"name", "Roof"},
                           {"origin", Array{-17, 15, -1}},
                           {"palette", Array{"oak_stairs[facing=west]", "spruce_log[axis=x]", "oak_slab"}},
                           {"layers", Array{Array{"A.B", "BBC"}, Array{".C.", ".CA"}}}};
            Object copy{{"op", "copy"}, {"part", "Roof"}, {"offset", Array{5, 0, -5}},
                        {"count", 3},   {"linked", true}, {"turns", turns}};
            if (mirror)
                copy["mirror"] = mirror == 1 ? "x" : "z";
            Object swap{{"op", "replace"},
                        {"from", "oak_stairs"},
                        {"to", "birch_stairs"},
                        {"part", "Roof"},
                        {"linked", true}};
            World base;
            base.put({320, 0, 320}, block("stone"));
            const auto draft = assist::preview(base, {{"steps", Array{pattern, copy, swap}}});
            verifyDiff(base, draft);
            auto earlySwap = swap;
            earlySwap.remove("linked");
            auto restore = swap;
            restore["from"] = "birch_stairs";
            restore["to"] = "oak_stairs";
            const auto staged = assist::preview(base, {{"steps", Array{pattern, earlySwap, copy, restore}}});
            expect(staged.linkedCopies == QList<int>{0, 0, 0, 3}, "offer linked edits only after the copy");
            auto filtered = swap;
            filtered["from"] = "oak_stairs[facing=west,half=bottom]";
            const auto oneDirection = assist::preview(base, {{"steps", Array{pattern, copy, filtered}}});
            expect(!compareDesigns(draft.model, oneDirection.model).updated &&
                       oneDirection.report["milestones"].toArray().last().toObject()["linked"].toInt() == 6 &&
                       !compareCopies(oneDirection.model, oneDirection.model.parts.first()).total(),
                   "filter in the source frame, then replicate with each occurrence's orientation");
            auto differences = compareCopies(draft.model, draft.model.parts.first());
            expect(draft.report["added"].toInt() == 32 && !differences.total(),
                   QString("rotated and reflected copies match native links. Mirror %1 turns %2, %3 "
                           "differences at %4")
                       .arg(mirror)
                       .arg(turns)
                       .arg(differences.total())
                       .arg(coords(differences.sample.value(0))));
            commit(base, draft);
            expect(!base.history.back().changes.contains(section({320, 0, 320})),
                   "unchanged section excluded from undo");
            const auto map = assist::readRegion(base, base.parts.first().source, {});
            const auto &linked = base.parts.first();
            Object pinpoint{{"op", "draw"},      {"part", "Roof"},
                            {"linked", true},    {"points", Array{Array{-17, 15, -1}}},
                            {"overwrite", true}, {"block", "dark_oak_stairs[facing=west,half=top]"}};
            Object detail{{"op", "pattern"},
                          {"part", "Roof"},
                          {"linked", true},
                          {"origin", Array{-17, 15, -1}},
                          {"palette", Array{"gold_block", "air"}},
                          {"layers", Array{Array{".AB"}}}};
            Object weather{{"op", "mix"},
                           {"part", "Roof"},
                           {"linked", true},
                           {"from", "oak_slab"},
                           {"palette", Array{"cherry_slab", "smooth_stone_slab"}}};
            auto revised = assist::preview(base, {{"steps", Array{pinpoint, detail, weather}}});
            verifyDiff(base, revised);
            expect(
                revised.report["added"].toInt() == 4 && revised.report["removed"].toInt() == 4 &&
                    revised.report["replaced"].toInt() == 16 && !compareCopies(revised.model, linked).total(),
                "individual cells, paired pattern additions and removals, seeded weathering rotate together");
            auto exception = base;
            auto first = orientedLocal({1, 0, 0}, linked.source.size(), linked.orientations.value(0));
            exception.parts[0].overrides[0].append(Box(first, first));
            auto excluded = assist::preview(exception, {{"steps", Array{detail}}});
            auto milestone = excluded.report["milestones"].toArray().first().toObject();
            expect(milestone["linked"].toInt() == 4 && milestone["skipped"].toInt() == 2 &&
                       milestone["skipped_copies"].toInt() == 1 &&
                       milestone["conflicts"].toArray().first().toObject()["reason"] == "exception",
                   "a protected cell skips the motif for that occurrence");
            linked.occurrence(0).each([&](Pos p) {
                expect(excluded.model.get(p) == base.get(p), "exception leaves the whole copy untouched");
            });
            linked.source.each([&](Pos p) {
                for (int i = 0; i < linked.copies.size(); ++i) {
                    auto cell = linked.copies[i] + orientedLocal(p - linked.source.lo, linked.source.size(),
                                                                 linked.orientations.value(i));
                    auto query = assist::readRegion(base, {}, {{"points", Array{assist::point(cell)}}});
                    auto link = query["cells"].toArray().first().toObject()["link"].toObject();
                    expect(link["part"] == "Roof" && link["source_at"].toArray() == assist::point(p) &&
                               link["copy_index"].toInt(-1) == i,
                           "point inside an oriented copy resolves to the source cell");
                }
            });
            for (auto k : {"origin", "palette", "layers"})
                pattern[k] = map.value(k);
            auto replay = assist::preview(World{}, {{"steps", Array{pattern}}});
            base.parts.first().source.each([&](Pos p) {
                expect(base.get(p) == replay.model.get(p), "map can be replayed as a pattern");
            });
            if (mirror == 1 && turns == 3)
                roundTrip(base);
            base.parts[0].pivotTwice = Pos(0, 0, 0);
            const auto partId = base.parts.first().uid;
            Object rotate{{"op", "transform"}, {"part", partId}, {"turns", 1}, {"offset", Array{-4, 0, 0}}};
            auto moved = assist::preview(base, {{"steps", Array{rotate}}});
            verifyDiff(base, moved);
            const auto &part = moved.model.parts.first();
            expect(part.uid == partId && part.source == Box({-22, 15, -1}, {-21, 16, 1}) &&
                       part.pivotTwice == Pos(2, 0, 0) && !compareCopies(moved.model, part).total(),
                   "turn a linked source about its explicit pivot without moving the copies");
            base.parts[0].pivotTwice.reset();
            base.undo();
            expect(base.count == 1 && base.parts.isEmpty(), "undo leaves remote section alone");
            base.undo(true);
            expect(base.chunks == draft.model.chunks && base.parts == draft.model.parts,
                   "redo exact geometry");
        }

    QRandomGenerator random(983451);
    for (int n = 0; n < 48; ++n) {
        World w;
        Array positions;
        for (int i = 0; i < 80; ++i) {
            Pos p{random.bounded(-19, 20), random.bounded(-3, 4), random.bounded(-19, 20)};
            if (i % 3)
                w.put(p, block("stone"));
            if (i % 4)
                positions.append(assist::point(p));
        }
        // Include removal of an entire section and an erase followed by a
        // reinsert. Only final differences should be shown in review.
        w.put({64, 0, 0}, block("glass"));
        Array edits{
            Object{{"op", "draw"}, {"block", "air"}, {"points", Array{Array{64, 0, 0}, positions.first()}}},
            Object{{"op", "draw"},
                   {"block", n % 2 ? "granite" : "stone"},
                   {"points", positions},
                   {"overwrite", true}},
            Object{{"op", "draw"},
                   {"block", "glass"},
                   {"area", Array{Array{-4, -1, -1}, Array{3, 1, 1}}},
                   {"overwrite", true}}};
        auto p = assist::preview(w, {{"steps", edits}});
        verifyDiff(w, p);
        commit(w, p);
        w.undo();
        expect(w.chunks == p.baseline.chunks && w.count == p.baseline.count, "undo sparse point edits");
    }
}
} // namespace

void assistCoreChecks() {
    renderChecks();
    catalogChecks();
    comparisonChecks();
    detailChecks();
    drawingChecks();
    World solid;
    solid.selection = Box({0, 0, 0}, {9, 9, 9});
    solid.selection->each([&](Pos p) { solid.put(p, block("stone")); });
    auto shell = proposal(solid, "Reduce survival material requirements by 25% while keeping the silhouette");
    expect(shell.model.count == 750 && shell.report["removed"].toInt() == 250, "item reduction");
    solid.selection->each([&](Pos p) {
        if (!shell.model.get(p))
            for (auto delta : dirs)
                expect(solid.selection->has(p + delta), "exterior remains intact");
    });
    World prices;
    prices.put({}, block("spruce_slab[type=double]"));
    prices.put({1, 0, 0}, block("stone"));
    prices.selection = prices.bounds();
    prices.extensions["UnitPrices"]["minecraft:spruce_slab"] = Tag::dbl(5);
    prices.extensions["UnitPrices"]["minecraft:stone"] = Tag::dbl(7);
    prices.extensions["UnitPrices"]["minecraft:water_bucket"] = Tag::dbl(4);
    auto saved = proposal(prices, "Reduce cost by 40%");
    expect(saved.report["costChange"].toInt() == -8 && saved.model.get({1, 0, 0}) == block("stone") &&
               assist::context(prices)["prices"].toObject()["minecraft:water_bucket"].toInt() == 4,
           "optimize actual items");
    World footprint;
    footprint.selection = Box({}, {8, 0, 8});
    auto pitched = proposal(footprint, "Build a roof then check the build");
    expect(pitched.model.selection->hi.y == 4 &&
               pitched.report["milestones"].toArray().last().toObject()["checked"].toInt() ==
                   pitched.model.count,
           "check full roof");
    const auto replay = assist::preview(World{}, pitched.plan);
    expect(replay.report == pitched.report && !compareDesigns(pitched.model, replay.model).updated,
           "replay on the original footprint and check the whole expanded roof");
    World w = loadFile(":/examples/Gabled Cottage.strata");
    w.selection = w.parts.first().source;
    auto source = *w.selection;
    auto old = projectBytes(w);
    auto p = proposal(w, "Make the whole roof lighter. Keep the ridge and pitch.");
    expect(p.editable && p.report["replaced"].toInt() == 54 && p.report["issues"].toInt() == 0 &&
               p.changed.size() == 54 && w.history.empty() && projectBytes(w) == old,
           "preview does not mutate live document");
    auto trialRoof = proposal(
        w, "Replace spruce stairs with oak stairs across all linked copies. Keep pitch, ridge and facing.");
    expect(trialRoof.report["replaced"].toInt() == 54 && !compareDesigns(trialRoof.model, p.model).updated,
           "cottage trial request");
    w.selection = w.bounds();
    w.begin("stale");
    refuse([&] { assist::accept(w, p); }, "changed selection");
    w.cancel();
    w.selection = source;
    w.begin("stale");
    w.put({0, 0, 0}, block("stone"));
    refuse([&] { assist::accept(w, p); }, "stale geometry");
    w.cancel();
    commit(w, p);
    expect(!compareCopies(w, w.parts.first()).total() && w.history.size() == 1, "single linked edit");
    for (auto pos : p.changed)
        expect(base(nameOf(w.get(pos))) == "minecraft:oak_stairs" &&
                   stateDefaults(w.get(pos)) == stateDefaults(p.baseline.get(pos)),
               "keep stair properties");
    roundTrip(w);
    w.undo();
    expect(!compareDesigns(p.baseline, w).updated && !w.revision, "undo all");
    w.undo(true);
    expect(!compareDesigns(p.model, w).updated, "redo all");
    w.undo();
    w.parts[0].overrides[0].append(Box({}, {}));
    w.put({0, 5, 2}, block("granite"));
    auto protectedRoof = proposal(w, "Switch spruce stairs to oak stairs across all copies");
    expect(protectedRoof.report["replaced"].toInt() == 52 &&
               protectedRoof.model.get({0, 5, 2}) == block("granite") &&
               w.get({0, 5, 1}) == protectedRoof.model.get({0, 5, 1}),
           "protected and manually modified copies");
    w.begin("Notes");
    Object memo{{"palette", "oak_planks, bricks"},
                {"brief", "Keep sightlines"},
                {"style", "Japanese"},
                {"decisions", "Preserve oak trim"}};
    assist::setMemory(w, memo);
    w.extensions["UnitPrices"]["minecraft:spruce_stairs"] = Tag::dbl(10);
    w.commit();
    auto cheaper = proposal(w, "Reduce cost by 30%");
    auto savings = cheaper.report["milestones"].toArray().first().toObject();
    expect(savings["targetMet"].toBool() && savings["savingsPercent"].toDouble() > 80, "measured savings");
    expect(assist::memory(loadProjectBytes(projectBytes(w))) == memo, "durable project notes");
    w.undo();
    expect(!w.extensions.contains("Assist"), "notes undo");
    for (auto invalid :
         QList<Object>{{{"op", "write"}},
                       {{"op", "generate"}, {"kind", "unknown"}},
                       {{"op", "replace"}, {"from", "spruce_stairs"}, {"to", "command_block"}},
                       {{"op", "replace"}, {"from", "spruce_stairs"}, {"to", "oak_stairs[facing=west]"}},
                       {{"op", "check"}, {"file", "untrusted"}},
                       {{"op", "check"}, {"area", Array{Array{1, 1.5, 3}, Array{3, 4, 5}}}},
                       {{"op", "resize"}, {"axis", "y"}, {"length", 1.5}},
                       {{"op", "generate"}, {"kind", "house"}, {"variant", 3}}})
        refuse([&] { assist::preview(w, {{"steps", Array{invalid}}}); }, "invalid plan");
    auto bridge = loadFile(":/examples/Suncrest Viaduct.strata");
    bridge.selection = bridge.parts.first().source;
    auto revision = proposal(bridge, "Widen Road and parapets by 2 along Z, repeat center.");
    expect(revision.model.count == 13916 && revision.model.parts.first() == bridge.parts.first() &&
               !compareCopies(revision.model, revision.model.parts.first()).total() &&
               !revision.report["issues"].toInt(),
           "bridge links, deck and support");
    bridge.parts.at(1).source.each(
        [&](Pos q) { expect(bridge.get(q) == revision.model.get(q), "independent gate"); });
    roundTrip(revision.model);
    World city = loadFile(":/trials/waterfront.strata");
    auto route = proposal(city, "Check access to A1");
    expect(!route.editable && route.routes.first().length >= 0, "named approach");
    auto district = proposal(city, "Raise the quay by three, widen the street from five to nine, increase "
                                   "two floors to three and change spruce roofing to brick.");
    auto checked = district.report["milestones"].toArray().first().toObject();
    auto result = assist::context(district.model)["district"].toObject();
    expect(district.model.count == 120143 && checked["entrances"].toInt() == 40 &&
               checked["crossings"].toInt() == 12 && result["raise"].toInt() == 3 &&
               result["street"].toInt() == 9 && result["floors"].toInt() == 3 && result["roof"] == "brick",
           "waterfront order");
    Box({-15, -4, -4}, {-9, 10, 4}).each([&](Pos q) {
        expect(city.get(q) == district.model.get(q), "protected gatehouse");
    });
    Pos barrel{5, 1, 6};
    city.put(barrel, block("barrel"));
    city.put(barrel + dirs[2], block("barrel"));
    protectSite(city, {barrel, barrel + dirs[2]}, true);
    auto blocked = proposal(city, "Why can’t I reach upstairs in A1?");
    expect(blocked.routes.first().obstacle == barrel &&
               blocked.report["milestones"].toArray().first().toObject()["protected"].toBool(),
           "protected obstruction");
    World blank;
    auto order = proposal(blank, "Build a Nordic house with a garden");
    expect(order.report["milestones"].toArray().size() == 3 && !order.report["issues"].toInt(),
           "compound order");
    commit(blank, order);
    roundTrip(blank);
    blank.undo();
    expect(!blank.count && blank.parts.isEmpty(), "undo whole commission");
    auto mill = sample();
    expect(
        proposal(mill, "Replace red wool with blue wool in Tower roof and flag").report["replaced"].toInt() >
            0,
        "named mill flag");
    expect(!proposal(mill, "Route from -5,6,2 to -5,11,1").routes.empty(), "mill approach");
}
void assistUiChecks(Editor &e) {
    const bool graphics = e.v->isValid();
    // Carry both agent plans through the native project and exchange writers.
    // The full graphics walkthrough leaves files for the installed Java readers.
    for (auto name : {QString("Lantern Walk"), QString("Four Lanterns Court")}) {
        QFile json(":/examples/" + name + ".plan.json");
        expect(json.open(QIODevice::ReadOnly), "open example " + name);
        World site;
        site.title = name;
        const auto plan = QJsonDocument::fromJson(json.readAll()).object();
        auto draft = assist::preview(site, plan);
        verifyDiff(site, draft);
        commit(site, draft);
        const bool court = name == "Four Lanterns Court";
        expect(site.count == (court ? 873 : 723) && draft.report["issues"].toInt() == 0,
               "agent example " + name);
        for (const auto &part : std::as_const(site.parts))
            expect(!compareCopies(site, part).total(), "links in " + name);
        roundTrip(site);
        if (graphics) {
            const QString stem = court ? "build/assist-court." : "build/assist-walk.";
            QStringList warnings;
            auto image = assist::exportPreview(site, deliveryBounds(site), warnings);
            expect(!image.isNull(), "embedded export preview for " + name);
            for (auto ext : {"strata", "litematic", "bp"})
                writeFile(site, stem + ext, deliveryBounds(site), image);
        }
    }
    auto open = [&](QString example, QString query, auto use) {
        e.assistTab->click();
        auto panel = e.assistPanel;
        auto provider = panel->findChild<QComboBox *>("assistProvider");
        provider->setCurrentIndex(provider->findData("offline"));
        expect(provider->currentData() == "offline", "explicit local test mode");
        auto prompt = panel->findChild<QPlainTextEdit *>("assistPrompt");
        if (!example.isEmpty())
            panel->findChild<QPushButton *>("assistExample" + example)->click();
        else
            prompt->setPlainText(query);
        expect(!prompt->toPlainText().isEmpty() && e.assistTab->isChecked(), "request tab");
        if (graphics && example == "0")
            expect(e.grab().save("build/assist-panel.png"), "capture sidebar");
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            seen = d->objectName() == "assistReview" && use(*d);
            if (d->isVisible())
                d->reject();
        });
        timer.start(graphics ? 260 : 0);
        panel->findChild<QPushButton *>("assistRun")->click();
        expect(seen, "review " + prompt->toPlainText());
    };
    e.load(loadFile(":/examples/Furnished Shop.strata"));
    auto prior = e.w;
    QFile shopPlan(":/examples/East Counter.plan.json");
    expect(shopPlan.open(QIODevice::ReadOnly), "open east counter plan");
    open({}, QString::fromUtf8(shopPlan.readAll()), [&](QDialog &dialog) {
        auto findings = dialog.findChild<QPlainTextEdit *>("assistFindings")->toPlainText();
        if (!findings.contains("East gate") || !findings.contains("West gate") ||
            !findings.contains("12 → 24") || !findings.contains("slot 8") ||
            (graphics && !dialog.grab().save("build/assist-counter.png")))
            return false;
        dialog.findChild<QPushButton *>("assistApply")->click();
        return true;
    });
    expect(e.w.history.size() == 1 && compareDesigns(prior, e.w).updated == 2 &&
               *e.w.tile({4, 62, 5}) == *prior.tile({4, 62, 5}) && e.w.entities == prior.entities,
           "review and apply only the two east counter updates");
    e.undo();
    expect(!compareDesigns(prior, e.w).updated && e.w.revision == prior.revision,
           "one undo restores the east sign and stock");
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.setSelection(e.w.parts.first().source);
    e.v->angle(-1.04f, .46f);
    {
        QScopedValueRollback selection(e.w.selection);
        e.w.selection.reset();
        e.v->fit(false);
    }
    if (graphics) {
        e.assistTab->click();
        auto panel = e.assistPanel;
        auto provider = panel->findChild<QComboBox *>("assistProvider");
        provider->setCurrentIndex(provider->findData("codex"));
        panel->findChild<QPushButton *>("assistExample0")->click();
        QCoreApplication::processEvents();
        expect(panel->findChild<QPushButton *>("assistRun")->text() == "Connect Codex" &&
                   e.grab().save("build/assist-codex.png"),
               "Codex entry point");
        liveViewportChecks(e);
    }
    open("0", {}, [&](QDialog &d) {
        auto links = d.findChild<QCheckBox *>("assistLinked");
        auto choices = d.findChild<QComboBox *>("assistAlternatives");
        auto apply = d.findChild<QPushButton *>("assistApply");
        auto copy = d.findChild<QPushButton *>("assistCopyPlan");
        if (!copy || !copy->isVisible() || !copy->isEnabled())
            return false;
        auto replay = [&] {
            copy->click();
            auto plan = QJsonDocument::fromJson(QApplication::clipboard()->text().toUtf8()).object();
            auto source = e.w;
            source.selection.reset();
            return assist::preview(source, plan).report["replaced"].toInt();
        };
        if (!links->isChecked() || choices->count() != 2 || !apply->text().contains("54"))
            return false;
        if (graphics) {
            auto gl = d.findChild<QOpenGLWidget *>("assistViewport");
            if (!gl || !gl->isValid() || !d.grab().save("build/assist-review.png"))
                return false;
            auto current = gl->grabFramebuffer();
            d.findChild<QPushButton *>("assistBefore")->click();
            if (current.isNull() || gl->grabFramebuffer() == current)
                return false;
            d.findChild<QPushButton *>("assistChanges")->click();
        } else if (replay() != 54)
            return false;
        links->click();
        if (!apply->text().contains("6 block") || (!graphics && replay() != 6))
            return false;
        choices->setCurrentIndex(1);
        d.findChild<QLineEdit *>("assistFollowup")->setText("Use oak instead");
        d.findChild<QPushButton *>("assistRefine")->click();
        if (!apply->isEnabled() || !apply->text().contains("54"))
            return false;
        d.findChild<QPushButton *>("assistDiscard")->click();
        return true;
    });
    expect(!e.w.revision && e.w.history.empty(), "discard");
    open("0", {}, [&](QDialog &d) {
        d.findChild<QPushButton *>("assistApply")->click();
        return true;
    });
    expect(e.w.history.size() == 1 && planMaterials(e.w, e.w.bounds()).blocks["minecraft:oak_stairs"] == 54,
           "approve");
    e.w.undo();
    expect(!e.w.revision && planMaterials(e.w, e.w.bounds()).blocks["minecraft:spruce_stairs"] == 54, "undo");
    const Pos detail(4, 7, 0);
    auto local = detail - e.w.parts.first().source.lo;
    e.w.parts[0].overrides[0].append(Box(local, local));
    const auto trim = QStringLiteral(
        R"({"steps":[{"op":"draw","part":"Roof profile","linked":true,"overwrite":true,"block":"birch_stairs[facing=west]","points":[[4,7,0]]}]})");
    open({}, trim, [&](QDialog &d) {
        auto links = d.findChild<QCheckBox *>("assistLinked");
        auto apply = d.findChild<QPushButton *>("assistApply");
        auto info = d.findChild<QPlainTextEdit *>("assistFindings");
        if (!links->isVisible() || !links->isChecked() || !apply->text().contains("8 block") ||
            !info->toPlainText().contains("exception"))
            return false;
        links->click();
        if (apply->text() != "Apply 1 block change" || info->toPlainText().contains("exception"))
            return false;
        links->click();
        apply->click();
        return true;
    });
    expect(planMaterials(e.w, e.w.bounds()).blocks["minecraft:birch_stairs"] == 8 &&
               base(nameOf(e.w.get({4, 7, 1}))) == "minecraft:spruce_stairs",
           "review and apply one detail except a protected copy");
    e.w.undo();
    expect(!e.w.revision && planMaterials(e.w, e.w.bounds()).blocks["minecraft:spruce_stairs"] == 54,
           "undo source detail and all touched copies");
    e.load(World{});
    const auto jsonPlan = QStringLiteral(
        R"({"plan":{"title":"Trial beam","steps":[{"op":"draw","name":"Beam","block":"oak_log[axis=x]","area":[[-3,5,0],[3,5,0]]},{"op":"copy","part":"Beam","offset":[0,0,2],"linked":true,"count":3}]},"report":{"added":1234},"review_token":"untrusted"})");
    open({}, jsonPlan, [&](QDialog &d) {
        auto apply = d.findChild<QPushButton *>("assistApply");
        if (!apply->isEnabled() || !apply->text().contains("28"))
            return false;
        apply->click();
        return true;
    });
    expect(e.w.count == 28 && e.w.history.size() == 1 && e.w.parts.size() == 1 &&
               !compareCopies(e.w, e.w.parts.first()).total(),
           "recheck pasted plan from scratch and apply in one edit");
    e.undo();
    expect(!e.w.count && e.w.parts.isEmpty(), "undo pasted plan");
    e.load(World{});
    // Dropping a plan on an existing, unsaved project must not open it as a
    // replacement world or contact the currently selected model.
    auto panel = e.assistPanel;
    auto mode = panel->findChild<QComboBox *>("assistProvider");
    mode->setCurrentIndex(mode->findData("codex"));
    e.apply("Unsaved work", [&] { e.w.put({-6, 63, 0}, block("stone")); });
    bool fileSeen = false;
    QTimer::singleShot(graphics ? 350 : 0, &e, [&] {
        if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            auto apply = dialog->findChild<QPushButton *>("assistApply");
            fileSeen = apply && apply->isEnabled() && apply->text().contains("723") &&
                       dialog->findChild<QComboBox *>("assistStage")->count() == 10 &&
                       (!graphics || dialog->grab().save("build/assist-plan.png"));
            if (fileSeen)
                apply->click();
            else
                dialog->reject();
        }
    });
    e.open(":/examples/Lantern Walk.plan.json");
    expect(fileSeen && e.w.count == 724 && e.w.history.size() == 2 && mode->currentData() == "codex",
           "local file opened in review over unsaved work");
    e.undo();
    expect(e.w.count == 1 && e.w.get({-6, 63, 0}) == block("stone") && e.w.parts.isEmpty(),
           "one undo restores original work after plan file review");
    panel->reviewFile(":/examples/missing.plan.json");
    expect(e.w.count == 1 && panel->findChild<QLabel *>("assistStatus")->text().contains("readable"),
           "fail closed on missing plan");
    e.load(World{});
    if (graphics) {
        // Show the dialog as the builder first sees it.
        QTemporaryDir sessions;
        expect(sessions.isValid() && qputenv("STRATA_SHARING_DIR", sessions.path().toLocal8Bit()),
               "temporary session folder");
        bool seen = false;
        QTimer::singleShot(140, &e, [&] {
            if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
                seen = dialog->findChild<QCheckBox *>("assistLocalAllow")->isChecked() &&
                       dialog->findChild<QPushButton *>("assistLocalFile")->isVisible() &&
                       dialog->grab().save("build/assist-local.png");
                dialog->reject();
            }
        });
        e.assistPanel->localAgent();
        qunsetenv("STRATA_SHARING_DIR");
        e.load(World{});
        expect(seen, "agents can connect from the start");
    }
    open("1", {}, [&](QDialog &d) {
        auto stage = d.findChild<QComboBox *>("assistStage");
        if (stage->count() != 3)
            return false;
        stage->setCurrentIndex(1);
        if (!graphics) {
            d.findChild<QPushButton *>("assistCopyPlan")->click();
            auto partial = QJsonDocument::fromJson(QApplication::clipboard()->text().toUtf8()).object();
            if (partial["steps"].toArray().size() != 1)
                return false;
        }
        d.findChild<QPushButton *>("assistApply")->click();
        return true;
    });
    expect(e.w.count &&
               std::ranges::none_of(e.w.parts, [](auto &part) { return part.name.contains("Garden"); }),
           "approve first milestone only");
    expect(e.w.extensions.contains("AssistCommission"), "saved future steps");
    e.load(loadProjectBytes(projectBytes(e.w)));
    e.assistTab->click();
    QTimer::singleShot(graphics ? 250 : 0, &e, [&] {
        if (auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            auto apply = d->findChild<QPushButton *>("assistApply");
            if (apply && apply->isEnabled())
                apply->click();
            else
                d->reject();
        }
    });
    e.assistPanel->findChild<QPushButton *>("assistResume")->click();
    expect(!e.w.extensions.contains("AssistCommission") &&
               std::ranges::any_of(e.w.parts, [](auto &part) { return part.name.contains("Garden"); }),
           "resume after reopen");
    e.w.undo();
    expect(e.w.extensions.contains("AssistCommission"), "undo restores future steps");
    e.load(World{});
    if (graphics) {
        open({}, "Show three Japanese castle designs", [&](QDialog &d) {
            auto options = d.findChild<QComboBox *>("assistAlternatives");
            if (options->count() != 3)
                return false;
            auto saved = d.grab().save("build/assist-castle.png");
            if (d.width() >= 1090 && d.height() >= 640) {
                auto tile = d.findChild<QPushButton *>("assistOption2");
                if (!tile || !tile->isVisible() || tile->icon().isNull())
                    return false;
                tile->click();
                if (options->currentIndex() != 2)
                    return false;
                d.findChild<QPushButton *>("assistOption0")->click();
            }
            d.findChild<QPushButton *>("assistApply")->click();
            return saved;
        });
        expect(e.w.count == 3903 && !e.w.parts.isEmpty(), "castle option");
        e.w.title = "Assist Castle";
        assist::setMemory(e.w, {{"style", "Japanese"}, {"brief", "Keep the courtyard and gateway open."}});
        roundTrip(e.w);
        for (auto ext : {"strata", "litematic", "bp"})
            writeFile(e.w, "build/assist-castle." + QString(ext), deliveryBounds(e.w));
    }
    e.load(World{});
}
