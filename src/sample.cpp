#include "placement.h"
#include <random>

// The ground, sails and tower crown can be inspected as independent parts.
World sample() {
    World w;
    w.title = "Briarwind Mill";
    w.description = "Enter from the south. The mill and house share a passage. "
                    "Climb the ladders to the gallery, upper mill floor and house loft.";
    std::mt19937 rng(515);
    auto pick = [&](std::initializer_list<Id> list) { return *(list.begin() + rng() % list.size()); };
    auto set = [&](int x, int y, int z, Id id) { w.put({x, y, z}, id); };
    auto box = [&](int x, int y, int z, int X, int Y, int Z, Id id) {
        Box({x, y, z}, {X, Y, Z}).each([&](Pos p) { w.put(p, id); });
    };
    auto empty = [&](int x, int y, int z, Id id) {
        if (!w.get({x, y, z}))
            set(x, y, z, id);
    };
    Id grass = block("grass_block"), moss = block("moss_block"), rock = block("stone"),
       stone = block("stone_bricks"), cobble = block("cobblestone"), andesite = block("andesite"),
       mc = block("mossy_cobblestone"), soil = block("dirt"), water = block("water"), sand = block("sand"),
       pine = block("spruce_log"), log = block("dark_oak_log"), timber = block("spruce_planks"),
       trim = block("dark_oak_planks"), oak = block("oak_planks"), slab = block("spruce_slab"),
       fence = block("spruce_fence"), lamp = block("lantern"), warm = block("shroomlight"),
       cream = block("smooth_sandstone"), white = block("white_wool"), linen = block("birch_planks"),
       teal = block("waxed_oxidized_cut_copper"), blue = block("prismarine_bricks"),
       dark = block("dark_prismarine"), copper = block("waxed_cut_copper"), brick = block("bricks"),
       leaves = block("oak_leaves[persistent=true]"), hedge = block("azalea_leaves[persistent=true]"),
       gold = block("yellow_terracotta");
    auto stoneMix = [&]() { return pick({stone, cobble, andesite, stone, stone, mc}); };
    auto roof = [&]() { return pick({teal, teal, blue, teal, teal, dark}); };
    auto plant = [&]() {
        return pick({block("poppy"), block("oxeye_daisy"), block("dandelion"), block("cornflower"),
                     block("red_tulip"), block("short_grass"), block("short_grass")});
    };
    auto pond = [](int x, int z) { return std::pow((x - 8.) / 8, 2) + std::pow((z - 12.) / 4.7, 2); };
    for (int x = -24; x <= 24; x++)
        for (int z = -20; z <= 20; z++) {
            double r = std::hypot(x / 22., z / 17.) + .033 * sin(.8 * x + .55 * z) +
                       .045 * cos(.7 * z - .33 * x) + .024 * (int(rng() % 3) - 1);
            if (r > 1)
                continue;
            bool wet = pond(x, z) < .97 + .1 * sin(x);
            int h = r < .81 ? 4 : r < .91 ? 3 : 2;
            if (wet && r > .91)
                wet = false;
            if (wet)
                h = 2;
            for (int y = 0; y <= h; y++) {
                Id id = pick({rock, cobble, rock, andesite, rock, mc});
                if (y > h - 2)
                    id = soil;
                if (y == h)
                    id = wet ? pick({sand, sand, block("gravel"), block("clay")})
                             : pick({grass, grass, grass, moss});
                if (y < h && r > .91)
                    id = stoneMix();
                set(x, y, z, id);
            }
            if (wet)
                continue;
            if (r > .73 && rng() % 8 == 0)
                empty(x, h + 1, z, pick({mc, hedge, hedge, leaves, block("moss_carpet")}));
            if (rng() % 6 == 0)
                empty(x, h + 1, z, plant());
        }
    for (int x = 0; x <= 16; x++)
        for (int z = 7; z <= 16; z++)
            if (pond(x, z) < 1.17 && w.get({x, 2, z}) && !w.get({x, 3, z})) {
                set(x, 3, z, water);
                if (z < 14 && rng() % 12 == 0)
                    set(x, 4, z, block("lily_pad"));
            }
    // Close the exposed pond edge where the ground falls away.
    for (int x = 0; x <= 16; ++x)
        for (int z = 7; z <= 16; ++z)
            if (w.get({x, 3, z}) == water)
                for (int i : {0, 1, 4, 5}) {
                    Pos bank = Pos(x, 3, z) + dirs[i];
                    if (!w.get(bank))
                        for (int y = 0; y <= 3; y++)
                            empty(bank.x, y, bank.z, y == 3 ? mc : rock);
                }
    // Tower, tapering walls, oak ring beams and the exterior gallery.
    int cx = -5, cz = -3;
    for (int y = 5; y <= 23; y++) {
        int r = y < 10 ? 5 : y < 17 ? 4 : 3;
        for (int x = -r; x <= r; x++)
            for (int z = -r; z <= r; z++) {
                int d = std::abs(x) + std::abs(z);
                if (d > r * 2 - 2)
                    continue;
                bool wall = std::abs(x) == r || std::abs(z) == r || d == r * 2 - 2;
                if (y == 5 || y == 10 || y == 17 || y == 23)
                    set(cx + x, y, cz + z, wall ? trim : timber);
                else if (wall) {
                    bool post = (std::abs(x) == r && std::abs(z) == r - 2) ||
                                (std::abs(z) == r && std::abs(x) == r - 2);
                    Id id = post ? pine : y < 10 ? stoneMix() : pick({cream, cream, cream, block("calcite")});
                    if ((y == 13 || y == 14 || y == 20 || y == 21) && (x == 0 || z == 0))
                        id = warm;
                    set(cx + x, y, cz + z, id);
                }
            }
    }
    for (int x = -6; x <= 6; x++)
        for (int z = -6; z <= 6; z++) {
            int d = std::abs(x) + std::abs(z);
            if (d > 10)
                continue;
            if (std::max(abs(x), abs(z)) >= 5) {
                set(cx + x, 10, cz + z, timber);
                bool corner = std::max(abs(x), abs(z)) == 5 && d == 9;
                if (std::max(abs(x), abs(z)) == 6 || d == 10 || corner) {
                    set(cx + x, 11, cz + z, fence);
                    if (d % 3 == 0)
                        set(cx + x, 9, cz + z, trim);
                    if (d == 9 && !corner)
                        set(cx + x, 12, cz + z, lamp);
                }
            }
        }
    for (int y = 23; y <= 31; y++) {
        int r = std::array{5, 5, 4, 3, 3, 2, 2, 1, 1}[y - 23];
        for (int x = -r; x <= r; x++)
            for (int z = -r; z <= r; z++) {
                int d = abs(x) + abs(z);
                if (d > 2 * r - std::min(2, r))
                    continue;
                set(cx + x, y, cz + z, y == 23 ? trim : y == 24 ? dark : d == 2 * r - 2 ? dark : roof());
            }
    }
    set(cx, 32, cz, copper);
    box(cx, 33, cz, cx, 35, cz, fence);
    box(cx + 1, 35, cz, cx + 3, 35, cz, block("red_wool"));
    set(cx + 1, 34, cz, block("red_wool"));
    for (int x : {-8, -2})
        box(x, 5, 2, x, 9, 2, log);
    box(-6, 6, 2, -4, 8, 2, trim);
    box(-5, 6, 2, -5, 8, 2, oak);
    auto hanging = block("lantern[hanging=true]");
    for (int x : {-7, -3}) {
        set(x, 9, 3, trim);
        set(x, 8, 3, hanging);
    }
    for (int x = -7; x <= -3; x++)
        set(x, 5, 3, stoneMix());
    // Attached gabled mill house.
    for (int z = -7; z <= 3; z++)
        for (int x = 1; x <= 11; x++) {
            set(x, 5, z, stoneMix());
            int top = 16 - abs(x - 6);
            for (int y = 6; y <= top; y++) {
                if (x != 1 && x != 11 && z != -7 && z != 3)
                    continue;
                bool post = (x == 1 || x == 6 || x == 11) && (z == 3 || z == -7);
                post |= (x == 1 || x == 11) && (z == -4 || z == 0);
                Id id = post ? pine : y < 8 ? stoneMix() : y == 11 ? trim : cream;
                if (z == 3 && y >= 8 && y <= 9 && (x == 3 || x == 4 || x == 8 || x == 9))
                    id = warm;
                if (x == 11 && y >= 8 && y <= 9 && (z == -2 || z == 1))
                    id = warm;
                if (z == 3 && y > 11 && (abs(x - 6) == y - 11))
                    id = timber;
                set(x, y, z, id);
            }
        }
    for (int x = -1; x <= 13; x++) {
        int y = 17 - abs(x - 6);
        for (int z = -9; z <= 5; z++) {
            bool edge = z == -9 || z == 5;
            Id id = edge ? trim : x == 6 || abs(x - 6) == 7 ? dark : roof();
            set(x, y, z, id);
            set(x, y - 1, z, edge ? timber : dark);
            if (x != 6 && abs(x - 6) < 7)
                set(x, y + 1, z, edge ? slab : block("waxed_oxidized_cut_copper_slab"));
        }
    }
    for (int x : {2, 5, 7, 10})
        box(x, 8, 4, x, 9, 4, block("spruce_trapdoor[facing=south,open=true]"));
    for (int x : {3, 4, 8, 9}) {
        set(x, 7, 4, moss);
        set(x, 8, 4, plant());
        set(x, 10, 4, slab);
    }
    box(6, 13, 3, 6, 14, 3, warm);
    box(5, 12, 4, 7, 12, 4, slab);
    for (int z : {-2, 1}) {
        set(12, 7, z, slab);
        set(12, 10, z, hanging);
    }
    box(9, 12, -6, 10, 19, -5, brick);
    box(9, 18, -6, 10, 18, -5, stone);
    box(9, 20, -6, 10, 20, -5, trim);
    // Four offset linen sails with copper bands, spars and a projecting hub.
    box(cx - 1, 19, 1, cx + 1, 21, 5, log);
    for (int i = 0; i < 4; i++) {
        auto sail = [&](int u, int v, int depth, Id id) {
            for (int j = 0; j < i; j++) {
                int t = u;
                u = -v;
                v = t;
            }
            set(cx + u, 20 + v, depth, id);
        };
        for (int v = 1; v <= 13; v++) {
            int x = (v + 1) / 2;
            if (v >= 4)
                for (int j = 1; j <= 4; j++) {
                    sail(x - j, v, 6,
                         v == 12             ? copper
                         : v == 4 || v == 13 ? oak
                                             : pick({white, white, white, block("smooth_quartz")}));
                }
            sail(x, v, 6, trim);
            if (v % 2)
                sail(x - 1, v, 6, timber);
            if (v == 4 || v == 13)
                for (int j = 1; j <= 4; j++)
                    sail(x - j, v, 6, linen);
        }
    }
    box(cx - 1, 19, 6, cx + 1, 21, 7, trim);
    set(cx, 20, 8, copper);
    // Footpath, field, fences and pond planting.
    for (int z = 4; z <= 16; z++) {
        int center = -5 + int(std::round(1.7 * sin((z - 5) * .51)));
        for (int x = center - 1; x <= center + 1 + (int)(rng() % 2); x++) {
            for (int y = 5; y >= 1; y--)
                if (w.get({x, y, z}) == grass || w.get({x, y, z}) == moss) {
                    set(x, y + 1, z, 0);
                    set(x, y, z,
                        pick(
                            {block("dirt_path"), block("coarse_dirt"), block("dirt_path"), block("gravel")}));
                    break;
                }
        }
    }
    for (int x = -16; x <= -10; x++)
        for (int z = 3; z <= 9; z++)
            if (1.3 * x * x + z * z * 2 < 370) {
                set(x, 4, z, block("farmland[moisture=7]"));
                set(x, 5, z, block("wheat[age=7]"));
            }
    Id farmRail = block("oak_fence");
    for (int x = -15; x <= -9; x++)
        set(x, 5, 10, farmRail);
    for (int x : {-9, -14})
        set(x, 6, 10, lamp);
    for (int x = -1; x < 14; x++)
        for (int z = 5; z <= 8; z++)
            if (pond(x, z) > 1.16) {
                if (rng() % 5 < 2)
                    set(x, 5, z, pick({leaves, hedge, block("flowering_azalea_leaves[persistent=true]")}));
                else if (rng() % 2)
                    empty(x, 5, z, plant());
            }
    for (int z = 6; z < 12; z++)
        for (int x = 2; x <= 4; x++)
            set(x, 5, z, slab);
    for (int x : {1, 5}) {
        box(x, 3, 10, x, 5, 10, pine);
        set(x, 6, 10, lamp);
    }
    auto tree = [&](int x, int z, int h, bool amber) {
        box(x, 4, z, x, h, z, log);
        for (int part = 0; part < 7; part++) {
            int dx = part ? int(rng() % 7) - 3 : 0, dz = part ? int(rng() % 7) - 3 : 0;
            Pos center(x + dx, h - (part ? 2 + rng() % 4 : 0), z + dz);
            line({x, h - 6, z}, center, [&](Pos v) { w.put(v, log); });
            for (int a = -3; a <= 3; a++)
                for (int b = -3; b <= 3; b++)
                    for (int c = -3; c <= 3; c++) {
                        if (a * a + b * b + c * c > 7 + int(rng() % 6))
                            continue;
                        Pos p = center + Pos(a, b, c);
                        Id id = amber ? pick({block("orange_wool"), gold, block("orange_terracotta"),
                                              block("orange_wool"), block("yellow_wool")})
                                      : pick({leaves, leaves, leaves, hedge});
                        if (!w.get(p))
                            w.put(p, id);
                    }
        }
    };
    tree(-16, -5, 14, false);
    tree(15, -5, 14, true);
    tree(15, 4, 9, false);
    tree(-12, -10, 17, false);

    // The two ground-floor doors face the approach. A third leads out to the gallery.
    auto door = [&](int x, int y, int z) {
        set(x, y, z, block("spruce_door[facing=north,half=lower]"));
        set(x, y + 1, z, block("spruce_door[facing=north,half=upper]"));
    };
    door(-5, 6, 2);
    door(6, 6, 3);
    door(-5, 11, 1);
    set(-5, 5, 3, block("stone_brick_stairs[facing=north]"));
    set(6, 5, 4, block("spruce_stairs[facing=north]"));
    for (Pos step : {Pos(6, 4, 5), Pos(6, 4, 6), Pos(5, 4, 6)}) {
        w.put(step, block("dirt_path"));
        w.put(step + dirs[2], 0);
    }
    box(0, 6, -2, 1, 7, -2, 0); // Passage through both walls.

    // The ladder shafts cut through each floor and have solid backings.
    auto ladder = block("ladder[facing=south]");
    box(-5, 6, -6, -5, 18, -6, pine);
    box(-5, 6, -5, -5, 18, -5, ladder);
    box(4, 11, -6, 8, 11, -2, timber);
    box(6, 6, -6, 6, 12, -6, ladder);
    for (int y : {9, 16, 22})
        set(-4, y, -3, hanging);
    set(6, 10, -3, hanging);
    set(4, 6, -5, block("crafting_table"));
    set(5, 6, -5, block("barrel[facing=south]"));
    set(-8, 6, -3, block("grindstone"));

    // Supply the wheat field with water within four blocks of every crop.
    set(-13, 4, 6, water);
    set(-13, 5, 6, block("lily_pad"));
    // Reconcile the landscaping with the finished building and roots.
    const QSet<Id> flowers{block("poppy"),      block("oxeye_daisy"), block("dandelion"),
                           block("cornflower"), block("red_tulip"),   block("short_grass")};
    const QSet<Id> foundations{stone, cobble, andesite, mc, timber, trim, log, pine};
    QList<Pos> rails, uprooted;
    Box site;
    w.visit(w.bounds(), [&](Pos p, Id id) {
        if (p.y <= 4)
            site.add(p);
        if (id == grass && foundations.contains(w.get(p + dirs[2])))
            w.put(p, soil);
        if (flowers.contains(id)) {
            auto below = w.get(p + dirs[3]);
            if (below != grass && below != soil && below != moss)
                uprooted << p;
        }
        if (id == fence || id == farmRail)
            rails << p;
    });
    for (auto p : uprooted)
        w.put(p, 0);
    for (auto p : rails)
        updateConnectionsAt(w, p);

    w.parts = {{"Site and pond", site, {}},
               {"Sails and hub", {{-18, 7, 6}, {8, 33, 8}}, {}},
               {"Tower roof and flag", {{-10, 23, -8}, {0, 35, 2}}, {}}};
    return w;
}
