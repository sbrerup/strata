#include "layers.h"

void layerChecks() {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Layer guide check failed: ") + why);
    };
    World w;
    check(indexLayers(w, {}).levels.empty(), "empty project");
    World defaults;
    Id stair = block("oak_stairs[half=top]");
    defaults.put({}, stair);
    defaults.put({1, 0, 0}, resolvedState(stair));
    auto stairs = readLayer(defaults, defaults.bounds(), 0, indexLayers(defaults, defaults.bounds()));
    check(stairs.types.size() == 1 && stairs.quantities.value(stairs.types.first()) == 2 &&
              layerState(stairs.types.first()).contains("facing=north") &&
              layerState(stair).contains("half=top"),
          "label omitted properties and combine equivalent states");
    Id brick = block("bricks"), east = block("oak_stairs[facing=east]"),
       west = block("oak_stairs[facing=west]");
    w.put({-3, -3000000, -4}, east);
    w.put({-2, -3000000, -4}, east);
    w.put({-3, -3000000, -3}, west);
    w.put({-3, 5000000, -3}, brick);
    auto area = w.bounds();
    auto index = indexLayers(w, area);
    check(index.levels == QList<int>{-3000000, 5000000}, "skip empty Y span");
    check(index.symbols.value(east) == 0 && index.symbols.value(west) != index.symbols.value(east),
          "distinct state symbols");
    auto first = readLayer(w, area, -3000000, index);
    check(first.at(-3, -4) == east && first.at(-3, -3) == west && !first.at(-2, -3) && !first.at(1, 1),
          "negative coordinates, holes and bounds");
    check(first.count == 3 && first.quantities.value(east) == 2 && first.quantities.value(west) == 1,
          "state counts");
    check(readLayer(w, area, 0, index).cells.empty(), "empty layer");
    auto last = readLayer(w, area, 5000000, index);
    check(last.area.size() == first.area.size() && last.at(-3, -3) == brick, "consistent map footprint");
    last.showBelow(w, true);
    check(!last.belowAt(-3, -4), "air gap between occupied levels");
    w.put({-3, 4999999, -4}, east);
    last.showBelow(w, true);
    check(last.belowAt(-3, -4) == east && !last.at(-3, -4) && last.count == 1 && last.types.size() == 1,
          "show the actual level below without counting it");
    last.showBelow(w, false);
    check(last.below.empty(), "disable reference");
    w.put({-3, 4999999, -4}, 0);
    auto image = layerImage(first, index, "Guide test");
    check(!image.isNull() && image.width() <= 4096 && image.height() <= 4096, "bounded PNG");
    Box slice({-3, -3000000, -4}, {-3, -3000000, -3});
    auto sub = indexLayers(w, slice);
    check(sub.levels.size() == 1 && readLayer(w, slice, sub.levels.first(), sub).count == 2, "selection");
    w.put({29999999, 5000000, -3}, brick);
    area = w.bounds();
    index = indexLayers(w, area);
    auto sparse = readLayer(w, area, 5000000, index);
    check(sparse.cells.empty() && sparse.count == 2,
          "large span keeps counts without allocating a dense grid");
    auto local = readLayer(w, area, -3000000, index);
    check(local.cropped && local.at(-3, -4) == east, "small footprint in sparse project");
    bool caught = false;
    try {
        layerImage(sparse, index, "Sparse test");
    } catch (const std::exception &) {
        caught = true;
    }
    check(caught, "oversize image rejected");
}
