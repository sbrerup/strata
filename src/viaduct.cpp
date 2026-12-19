#include "parts.h"

World viaduct() {
    World w;
    w.title = "Suncrest Viaduct";
    w.description = "Twelve arches carry the east road. The seventh span stands apart. "
                    "Climb the ladder inside its south wall to reach the beacon.";
    auto put = [&](int x, int y, int z, Id id) { w.put({x, y, z}, id); };
    auto fill = [&](int x, int y, int z, int X, int Y, int Z, Id id) {
        Box({x, y, z}, {X, Y, Z}).each([&](Pos p) { w.put(p, id); });
    };
    Id ashlar = block("cut_sandstone"), cream = block("smooth_sandstone"),
       relief = block("chiseled_sandstone"), rust = block("red_terracotta"),
       amber = block("smooth_red_sandstone"), stone = block("tuff_bricks"), coping = block("polished_tuff"),
       dark = block("dark_prismarine"), teal = block("waxed_oxidized_cut_copper"), gold = block("gold_block"),
       light = block("shroomlight"), lamp = block("lantern");

    // Half piers on either edge form a double pier where two spans meet.
    constexpr int rise[] = {14, 14, 14, 13, 12, 10, 0};
    for (int x = 0; x < 13; ++x) {
        int d = std::abs(x - 6), spring = rise[d];
        for (int y = spring; y < 16; ++y) {
            Id core = y < 4 ? stone : y == 9 ? coping : ashlar;
            fill(x, y, -3, x, y, 3, core);
            for (int sign : {-1, 1}) {
                int z = sign * 4;
                Id face = y < 4 ? stone : y == 9 ? dark : rust;
                if (d < 6 && y < spring + 2)
                    face = d == 0 ? amber : d % 2 ? ashlar : cream;
                put(x, y, z, face);
                if (d == 6)
                    put(x, y, z + sign, y < 4 ? coping : y == 9 ? teal : y == 13 ? relief : cream);
            }
        }
        // Cornice, inset road and low parapets. Keep the center lane level.
        fill(x, 16, -5, x, 16, 5, dark);
        fill(x, 17, -4, x, 17, 4, coping);
        fill(x, 17, -1, x, 17, 1, block("polished_andesite"));
        for (int sign : {-1, 1}) {
            put(x, 17, sign * 3, ashlar);
            put(x, 17, sign * 5, teal);
            put(x, 18, sign * 4, d % 3 == 0 ? cream : ashlar);
            put(x, 19, sign * 4, d % 3 == 0 ? dark : block("dark_prismarine_slab"));
            if (d == 6) {
                fill(x, 0, sign * 6, x, 1, sign * 6, stone);
                fill(x, 2, sign * 6, x, 2, sign * 6, coping);
                put(x, 13, sign * 6, teal);
            }
            if (!d) {
                put(x, 15, sign * 5, gold);
                put(x, 20, sign * 4, lamp);
            }
        }
    }

    Box bay = w.bounds();
    stackCopies(w, bay, 0, 11, 0, "Arcade bay");
    const auto gate = w.parts[0].copies.takeAt(5);
    w.selection.reset();
    int c = gate.x + 6;

    // The independent gatehouse straddles the road. Its occupiable lantern
    // room has four corner columns, a lit sun motif and a stepped copper cap.
    fill(c - 4, 18, -4, c + 4, 20, 4, 0);
    for (int side : {-1, 1}) {
        for (int end : {-1, 1}) {
            int x = c + 4 * end, z = 4 * side;
            fill(x, 18, z, x - end, 29, z - side, cream);
            fill(x, 18, z, x - end, 19, z - side, stone);
            fill(x, 22, z, x - end, 22, z - side, amber);
            put(x, 21, z + side, lamp);
            put(x, 20, z + side, teal);
            put(x, 27, z + side, gold);
            put(x, 28, z + side, teal);
            put(x, 29, z + side, lamp);
            put(x, 22, 2 * side, cream);
        }
        fill(c - 2, 18, 4 * side, c + 2, 29, 4 * side, rust);
        fill(c - 1, 19, 4 * side, c + 1, 21, 4 * side, light);
        fill(c - 2, 23, 5 * side, c + 2, 23, 5 * side, teal);
        for (int offset : {-2, 0, 2}) {
            fill(c + offset, 25, 4 * side, c + offset, 28, 4 * side, light);
            put(c + offset, 29, 4 * side, relief);
            fill(c + 4 * side, 25, offset, c + 4 * side, 28, offset, light);
        }
        for (int offset : {-1, 1})
            fill(c + 4 * side, 25, offset, c + 4 * side, 29, offset, ashlar);
    }
    fill(c - 4, 23, -4, c + 4, 23, 4, ashlar);
    fill(c - 4, 24, -4, c + 4, 24, 4, dark);
    fill(c + 2, 18, 3, c + 2, 25, 3, block("ladder[facing=north]"));
    for (int y = 30; y <= 36; ++y) {
        int r = 36 - y;
        fill(c - r, y, -r, c + r, y, r, y == 30 || y == 34 ? dark : teal);
    }
    fill(c, 36, 0, c, 40, 0, gold);
    fill(c + 1, 39, 0, c + 4, 40, 0, block("red_wool"));
    put(c + 5, 40, 0, block("red_wool"));

    w.parts.append({"Sun gate", {gate, gate + Pos(12, 40, 12)}, {}});
    w.parts.append({"Copper spire", {{c - 6, 30, -6}, {c + 6, 40, 6}}, {}});
    w.parts.append({"Road and parapets", {{0, 16, -5}, {155, 20, 5}}, {}});
    validateParts(w.parts);
    return w;
}
