#include "assistgen.h"
#include "alternatives.h"
#include "parts.h"
#include "planning.h"
#include "site.h"

void assistGenerationChecks() {
    auto check = [](bool ok, const QString &label) {
        if (!ok)
            fail("Assist generation: " + label);
    };
    const Pos anchor{-17, 55, -29};
    struct Example {
        QString kind;
        Pos minimum, size;
    };
    const Example examples[]{{"house", {7, 6, 7}, {13, 12, 11}},  {"castle", {13, 8, 13}, {31, 19, 27}},
                             {"tower", {5, 7, 5}, {9, 16, 9}},    {"market", {5, 5, 5}, {13, 7, 7}},
                             {"interior", {5, 3, 5}, {9, 5, 7}},  {"garden", {5, 3, 5}, {15, 8, 15}},
                             {"entrance", {5, 5, 1}, {11, 9, 3}}, {"floor", {1, 1, 1}, {11, 1, 9}},
                             {"roof", {3, 1, 3}, {11, 6, 9}}};
    for (auto &example : examples)
        for (Pos size : {example.minimum, example.size})
            for (int variant = 0; variant < 3; ++variant) {
                Box area(anchor, anchor + size - 1);
                World w;
                w.begin("Build");
                QString label = example.kind + " " + QString::number(variant) + " " + dims(size);
                assist::generate(w, area,
                                 {{"kind", example.kind},
                                  {"variant", variant},
                                  {"seed", 187},
                                  {"style", variant == 2 ? "Japanese" : "Medieval"}});
                check(w.commit() && w.count && !w.parts.empty(), label + " commit");
                auto built = w.bounds();
                if (example.kind != "roof")
                    check(area.has(built.lo) && area.has(built.hi), label + " scope");
                auto report = checkBuild(w, built, false, CheckScope::Standalone);
                if (report.count) {
                    const auto &issue = report.issues.front();
                    fail(label + " " + coords(issue.pos) + " " + nameOf(issue.id) + " " + issue.reason);
                }
                for (auto &part : std::as_const(w.parts))
                    if (!part.copies.empty())
                        check(!compareCopies(w, part).total(), label + " linked copies");
                if (example.kind == "castle" || example.kind == "house") {
                    auto start = anchor + Pos(size.x / 2, 1, 0);
                    auto finish = start + Pos(0, 0, size.z / 2);
                    auto reaches = [&](Pos target) {
                        return traceRoute([&](Pos p) { return w.get(p); }, area, start, target).length >= 0;
                    };
                    check(reaches(finish), label + " entry");
                    if (example.kind == "castle") {
                        auto tower = w.parts.at(1);
                        check(tower.copies.size() == 3, label + " four towers");
                        for (int i = -1; i < 3; i++) {
                            auto box = tower.occurrence(i);
                            auto center = box.lo + Pos(box.size().x / 2, 1, box.size().z / 2);
                            check(reaches(center), label + " tower access " + coords(center));
                        }
                        auto keep = w.parts.at(2).source;
                        check(reaches(keep.lo + Pos(keep.size().x / 2, 1, keep.size().z / 2)),
                              label + " keep access");
                    }
                }
                auto count = w.count;
                w.undo();
                check(!w.count && w.parts.empty(), label + " undo");
                w.undo(true);
                check(w.count == count, label + " redo");
            }

    World w;
    Box area(anchor, anchor + Pos(8, 4, 8));
    Box slab(anchor, anchor + Pos(8, 0, 8));
    slab.each([&](Pos p) { w.put(p, block("diamond_block")); });
    assist::generate(w, area, {{"kind", "interior"}, {"style", "Japanese"}});
    slab.each([&](Pos p) { check(w.get(p) == block("diamond_block"), "preserve existing floor"); });
    auto refused = [&](QString kind, Box scope) {
        auto count = w.count;
        auto parts = w.parts;
        try {
            assist::generate(w, scope, {{"kind", kind}});
        } catch (const std::runtime_error &) {
            check(w.count == count && w.parts == parts, "refusal leaves staged model intact");
            return;
        }
        fail("Expected generation refusal: " + kind);
    };
    refused("market", area);
    refused("castle", area);
    refused("roof", slab);
    World survey;
    slab.each([&](Pos p) { survey.put(p, block("cobblestone")); });
    w = {};
    attachSite(w, survey, slab.lo);
    refused("market", area);
    assist::generate(w, area, {{"kind", "interior"}});
    check(!siteChanges(w, area).replacements, "preserve the surveyed floor");
    w = {};
    Tag tile;
    tile["id"] = QString("minecraft:barrel");
    w.put(anchor, block("barrel"), &tile);
    refused("floor", area);
    refused("roof", area);
    check(w.tile(anchor) && *w.tile(anchor) == tile, "preserve block data");
    w = {};
    w.put(anchor + Pos(0, 1, 0), block("gold_block"));
    assist::generate(
        w, area, {{"kind", "floor"}, {"variant", 2}, {"material", "oak_planks"}, {"trim", "stone_bricks"}});
    check(w.get(anchor) == block("oak_planks") && w.get(anchor + dirs[0]) == block("stone_bricks") &&
              w.get(anchor + dirs[2]) == block("gold_block"),
          "checker floor stays on first layer");
    w = {};
    w.put(slab.hi, block("stone"));
    assist::generate(w, slab, {{"kind", "roof"}, {"material", "oak_planks"}});
    check(w.bounds().hi.y == anchor.y + 4 && base(nameOf(w.get(anchor))) == "minecraft:oak_stairs",
          "pitch grows above a flat footprint");
    w = {};
    QJsonObject step{{"kind", "garden"}, {"name", "Orchard"}, {"style", "cherry"}, {"seed", 754}};
    assist::generate(w, area, step);
    Pos shift{18, 0, 0};
    assist::generate(w, {area.lo + shift, area.hi + shift}, step);
    area.each([&](Pos p) { check(w.get(p) == w.get(p + shift), "seeded details repeat across locations"); });
    check(w.parts.size() == 4 && w.parts.at(2).name == "Orchard 2" &&
              loadProjectBytes(projectBytes(w)).parts == w.parts,
          "unique named parts round trip");
}
