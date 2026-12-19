#include "world.h"

void intentChecks() {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Placement check failed: ") + why);
    };
    QTemporaryDir tmp;
    check(tmp.isValid(), "temporary folder");
    QDir out(qEnvironmentVariable("STRATA_INTENT_FIXTURES", tmp.path()));
    auto span = [](int x, int end) { return Box({x, 0, 0}, {end, 0, 0}); };
    Id stone = block("stone"), dirt = block("dirt");
    auto verify = [&](const World &w) {
        check(deliveryBounds(w) == span(0, 12) && w.count == 2 && clearCount(w, span(0, 12)) == 4,
              "pier margins and coverage");
        Pattern p;
        p.copy(w, deliveryBounds(w));
        World site;
        span(-1, 13).each([&](Pos q) { site.put(q, dirt); });
        p.stamp(site, {});
        for (int x = -1; x <= 13; ++x) {
            Id expected = x == 1 || x == 11 ? stone : x == 0 || x == 2 || x == 10 || x == 12 ? 0 : dirt;
            check(site.get({x, 0, 0}) == expected, "crossing survives on disposable dirt site");
        }
    };
    // Two named regions with clear margins and a seven-cell crossing.
    World piers;
    piers.title = "Two piers";
    piers.put({1, 0, 0}, stone);
    piers.put({11, 0, 0}, stone);
    piers.intent.mark(span(10, 12), true, "East pier");
    piers.intent.mark(span(0, 2), true, "West pier");
    auto path = tmp.filePath("input.litematic");
    writeFile(piers, path, deliveryBounds(piers));
    auto imported = loadFile(path);
    verify(imported);
    check(imported.intent == piers.intent, "named footprints");
    imported.extensions["Site"]["Version"] = 1;
    auto encoded = projectBytes(imported);
    check(decode(gzipData(encoded, false)).value("StrataVersion") == 3, "new project version");
    auto reopened = loadProjectBytes(encoded);
    check(reopened.extensions == imported.extensions && reopened.intent == imported.intent,
          "native metadata");
    verify(reopened);

    World original, twice;
    original.put({5, 0, 0}, stone);
    original.intent.mark(span(0, 9), true, "Pier");
    Pattern repeated;
    repeated.copy(original, span(0, 9));
    repeated.stamp(twice, {});
    repeated.stamp(twice, {1, 0, 0});
    auto file = tmp.filePath("overlap.litematic");
    writeFile(twice, file, deliveryBounds(twice));
    auto once = loadFile(file);
    int addressed = 0;
    for (const auto &r : once.intent.regions)
        addressed += r.mask.isEmpty() ? int(r.area.volume()) : r.mask.count(true);
    check(addressed == 11 && once.count == 1 && once.get({6, 0, 0}) == stone &&
              clearCount(once, span(0, 10)) == 10,
          "overlapping regions do not issue duplicate placements");
    World empty;
    empty.intent.mark(span(-2, 2), true, "Excavate");
    World fresh;
    fresh.put({-20, 0, 0}, stone);
    fresh.put({-18, 0, 0}, stone);
    fresh.put({300000, 0, 0}, stone);
    for (QString ext : {".litematic", ".bp", ".strata"}) {
        auto roundtrip = [&](const World &w, const QString &name, Box area) {
            auto path = out.filePath(name + ext);
            writeFile(w, path, area);
            return loadFile(path);
        };
        auto result = roundtrip(reopened, "piers", deliveryBounds(reopened));
        verify(result);
        if (ext != ".bp")
            check(result.intent == piers.intent, "region names retained after native reopen");
        else {
            auto masked = loadProjectBytes(projectBytes(result));
            check(masked.intent == result.intent, "sparse Axiom mask survives native save");
            verify(masked);
            auto copy = masked.intent.clipped(span(0, 12));
            copy.transform({13, 1, 1}, Transform::Rotate);
            copy.translate({-4, 2, 1});
            check(copy.clears({-4, 2, 3}) && !copy.clears({-4, 2, 4}), "rotated sparse clear");
            verify(roundtrip(masked, "from-axiom", deliveryBounds(masked)));
        }

        auto excavate = roundtrip(empty, "excavate", deliveryBounds(empty));
        check(!excavate.count && deliveryBounds(excavate) == span(-2, 2) &&
                  clearCount(excavate, span(-3, 3)) == 5,
              "all-air region across section boundary");
        auto sparse = roundtrip(fresh, "sparse", deliveryBounds(fresh));
        check(sparse.count == 3 && !clearCount(sparse, deliveryBounds(sparse)),
              "no incidental clearing at gaps");
        if (ext != ".strata") {
            auto clipped = roundtrip(piers, "selection", span(2, 10));
            check(!clipped.count && deliveryBounds(clipped) == span(2, 10) &&
                      clearCount(clipped, span(0, 12)) == 2,
                  "selection clips both margins, skips gap");
        }
    }

    auto before = empty.intent;
    empty.begin("Protect crossing");
    empty.intent.mark(span(-1, 1), false);
    check(empty.commit() && clearCount(empty, span(-2, 2)) == 2, "intent-only edit");
    empty.undo();
    check(empty.intent == before, "undo placement");
    empty.undo(true);
    check(!empty.intent.clears({0, 0, 0}), "redo placement");
    empty.begin("Cancel");
    empty.intent.mark(span(0, 0), true);
    empty.cancel();
    check(!empty.intent.clears({0, 0, 0}), "cancel placement");

    World room;
    room.put({}, stone);
    Tag stand;
    stand["id"] = QString("minecraft:armor_stand");
    stand["Pos"] = Tag::array(6);
    stand["Pos"].list = {Tag::dbl(-2.5), Tag::dbl(3), Tag::dbl(.5)};
    room.entities.list.push_back(stand);
    auto footprint = deliveryBounds(room);
    check(footprint == Box({-3, 0, 0}, {0, 3, 0}), "entity outside solids in full bounds");
    for (QString ext : {".litematic", ".bp", ".strata"}) {
        auto path = tmp.filePath("room" + ext);
        writeFile(room, path, footprint);
        auto loaded = loadFile(path);
        check(loaded.entities == room.entities && !clearCount(loaded, footprint),
              "entity in untouched space");
    }

    PlacementIntent wide;
    wide.mark({{0, 0, 0}, {9999, 3, 9999}}, true);
    wide.mark({{1, 1, 1}, {9998, 2, 9998}}, false);
    check(wide.regions.size() == 6 && !wide.clears({2, 1, 3}), "sparse cut in a 400-million-cell footprint");
    World hull;
    hull.intent = wide;
    check(clearCount(hull, wide.bounds()) == 400000000 - 9998 * 2 * 9998, "large clear count");
    for (const auto &r : wide.regions)
        check(r.mask.isEmpty(), "box subtraction stays compact");
}
