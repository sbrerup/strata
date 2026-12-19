#include "assistgen.h"
#include "details.h"
#include "parts.h"
#include "placement.h"
#include "site.h"
#include "style.h"

namespace {
struct Palette {
    QString wall = "white_terracotta", frame = "dark_oak_log", floor = "spruce_planks",
            masonry = "stone_bricks", tile = "spruce_stairs", color = "red", leaves = "oak_leaves";
};

Palette palette(QString style) {
    style = style.toLower();
    if (style.contains("modern"))
        return {"white_concrete", "gray_concrete", "birch_planks", "smooth_stone", "quartz_stairs", "cyan"};
    if (style.contains("japan") || style.contains("sakura") || style.contains("cherry"))
        return {"white_terracotta",  "stripped_mangrove_log", "cherry_planks",
                "polished_andesite", "deepslate_tile_stairs", "pink",
                "cherry_leaves"};
    if (style.contains("desert") || style.contains("sandstone"))
        return {"smooth_sandstone", "orange_terracotta",    "cut_sandstone",
                "sandstone",        "red_sandstone_stairs", "cyan"};
    if (style.contains("gothic") || style.contains("dark") || style.contains("blackstone") ||
        style.contains("nether"))
        return {"deepslate_bricks",           "polished_blackstone", "dark_oak_planks",
                "polished_blackstone_bricks", "nether_brick_stairs", "red"};
    if (style.contains("fantasy"))
        return {"calcite", "stripped_dark_oak_log",  "birch_planks", "stone_bricks", "warped_stairs",
                "purple",  "flowering_azalea_leaves"};
    if (style.contains("nordic") || style.contains("ice") || style.contains("spruce"))
        return {"spruce_planks", "dark_oak_log",          "stripped_spruce_wood",
                "cobblestone",   "deepslate_tile_stairs", "blue"};
    if (style.contains("jungle"))
        return {"jungle_planks",   "jungle_log", "bamboo_planks", "mossy_stone_bricks",
                "dark_oak_stairs", "lime",       "jungle_leaves"};
    return {};
}

Id material(const QJsonObject &step, QString key, QString fallback, bool stairs = false) {
    auto name = step.value(key).toString(fallback);
    if (name.startsWith("minecraft:"))
        name.remove(0, 10);
    if (!blockRegistry().contains(name) ||
        (!(stairs && name.endsWith("_stairs")) && !supportsFace(block(name), dirs[2])))
        fail("Choose a solid building block for " + key + ".");
    return block(name);
}

// Work in local coordinates so repeating a design at a new anchor preserves
// both its pattern and its seeded details. Validate before touching the draft.
struct Design {
    Pattern p;
    QString kind, title;
    Palette kit;
    int X, Y, Z, variant;
    quint32 seed;
    Id main, trim, floor, stairs, accent, leaves;
    bool pagoda;
    Id glass = block("light_blue_stained_glass"), lamp = block("lantern");
    explicit Design(Pos size, const QJsonObject &step)
        : kind(step.value("kind").toString()), title(step.value("name").toString().trimmed()),
          kit(palette(step.value("style").toString())), X(size.x - 1), Y(size.y - 1), Z(size.z - 1),
          variant(step.value("variant").toInt()), seed(step.value("seed").toInt()) {
        p.size = size;
        if (title.isEmpty()) {
            title = kind;
            title[0] = title.at(0).toUpper();
        }
        bool stone = kind == "tower" || kind == "castle" || kind == "entrance";
        bool pitched = kind == "roof" && variant != 2;
        auto fill = stone || kind == "garden" ? kit.masonry
                    : kind == "house"         ? kit.wall
                    : pitched                 ? kit.tile
                                              : kit.floor;
        main = material(step, "material", fill, pitched);
        pagoda = kit.leaves == "cherry_leaves";
        trim = material(step, "trim", stone && !pagoda ? "polished_deepslate" : kit.frame);
        floor = block(kit.floor);
        stairs = block(kit.tile);
        leaves = block(kit.leaves + "[persistent=true]");
        accent = block(kit.color + "_wool");
    }

    quint32 noise(int x, int z, int y = 0) const {
        quint32 n = quint32(PosHash{}({x, y, z})) ^ seed;
        n = (n ^ (n >> 16)) * 0x7feb352du;
        return n ^ (n >> 15);
    }
    void put(int x, int y, int z, Id id) {
        if (id)
            p.blocks[{x, y, z}] = id;
        else
            p.blocks.erase({x, y, z});
    }
    void part(QString label, Box area, QList<Pos> copies = {}) {
        p.parts.append({title.left(80 - label.size()) + label, area, copies});
    }
    void paving() {
        for (int x = 0; x <= X; ++x)
            for (int z = 0; z <= Z; ++z) {
                bool edge = x == 0 || x == X || z == 0 || z == Z;
                put(x, 0, z, (variant == 1 && edge) || (variant == 2 && (x + z) % 2) ? trim : main);
            }
    }

    // Use the same hip corners, ridge and stair orientation as Alternatives.
    // On low houses, terrace the ridge rather than exceeding the requested box.
    void roof(int baseY, bool house) {
        Id surface = house ? stairs : main;
        if (variant == 2) {
            for (int x = 0; x <= X; ++x)
                for (int z = 0; z <= Z; ++z) {
                    bool rim = !x || !z || x == X || z == Z;
                    bool skylight = house && std::abs(x - X / 2) <= 1 && std::abs(z - Z / 2) <= 1;
                    put(x, baseY, z, rim ? trim : skylight ? glass : house ? floor : main);
                    if (house && rim && baseY < Y)
                        put(x, baseY + 1, z, block("stone_brick_slab"));
                }
            return;
        }
        QString id = nameOf(surface).mid(10);
        if (!id.endsWith("_stairs")) {
            if (id.endsWith("_planks"))
                id.chop(7);
            else if (id.endsWith("bricks") || id.endsWith("tiles"))
                id.chop(1);
            if (blockRegistry().contains(id + "_stairs"))
                surface = block(id + "_stairs");
        }
        bool stair = nameOf(surface).endsWith("_stairs");
        auto cap = roofOption(p.size, stair ? surface : stairs, trim, variant == 1);
        if (!house)
            p.size.y = std::max(p.size.y, cap.size.y);
        for (auto &[q, tile] : cap.blocks) {
            int y = std::min(baseY + q.y, p.size.y - 1);
            if (house && q.x >= 1 && q.x < X && q.z >= 1 && q.z < Z &&
                (q.x == 1 || q.x == X - 1 || q.z == 1 || q.z == Z - 1))
                for (int j = baseY; j < y; ++j)
                    put(q.x, j, q.z, j == baseY || q.x == X / 2 || j == y - 1 ? trim : main);
            put(q.x, y, q.z, y < baseY + q.y || tile == trim ? trim : stair ? tile : surface);
        }
    }

    void furnish(int left, int right, int front, int back) {
        const int center = (left + right) / 2;
        for (int z = front; z <= back; ++z)
            put(center, 0, z, z == front || z == back ? trim : accent);
        put(right, 1, back, block("barrel[facing=north]"));
        put(right, 2, back, lamp);
        put(right, 1, front, block("crafting_table"));
        if (variant == 0) {
            put(left, 1, back, block(kit.color + "_bed[part=head,facing=south]"));
            put(left, 1, back - 1, block(kit.color + "_bed[part=foot,facing=south]"));
            put(left, 1, front, block("bookshelf"));
        } else {
            for (int z = front; z <= back; ++z) {
                put(left, 1, z, block(variant == 1 ? "bookshelf" : "furnace[facing=east]"));
                if (variant == 1)
                    put(left, 2, z, block("bookshelf"));
            }
            put(right, 1, (front + back) / 2,
                block(variant == 1 ? "lectern[facing=west]" : "smithing_table"));
        }
        if (right - left >= 4 && back - front >= 3) {
            put(left + 1, 1, back, trim);
            put(left + 1, 2, back, block("potted_fern"));
            put(right - 1, 1, back, block("spruce_stairs[facing=south]"));
            put(right - 1, 1, front, block("spruce_stairs[facing=north]"));
            if (variant == 1) {
                for (int x = left; x <= left + 1; ++x)
                    for (int y = 1; y <= 2; ++y)
                        put(x, y, front, block("bookshelf"));
            } else if (variant == 2) {
                put(left + 1, 1, front, block("barrel[facing=south]"));
                put(left + 1, 2, front, block("lantern"));
            } else {
                put(left, 2, front, block("potted_blue_orchid"));
                put(right, 1, (front + back) / 2, block("bookshelf"));
            }
        }
    }
    void house() {
        int baseY = std::clamp(Y - (variant == 2 ? 1 : X / 2), 4, 8);
        if (baseY > 5 && baseY < 8)
            baseY = 5;
        for (int x = 0; x <= X; ++x)
            for (int z = 0; z <= Z; ++z) {
                bool porch = !x || x == X || !z || z == Z;
                put(x, 0, z, porch ? block(kit.masonry) : floor);
                if (porch)
                    continue;
                bool side = x == 1 || x == X - 1, end = z == 1 || z == Z - 1;
                if (baseY == 8)
                    put(x, 4, z, floor);
                if (!side && !end)
                    continue;
                int along = side ? z - 1 : x - 1;
                for (int y = 1; y < baseY; ++y) {
                    bool frame = (side && end) || along % 4 == 0 || y % 4 == 0 || y == baseY - 1;
                    bool window = y % 4 >= 2 && along % 4 != 3;
                    put(x, y, z, frame ? trim : window ? glass : main);
                }
            }
        roof(baseY, true);
        put(X / 2, 1, 1, block("spruce_door[facing=north,half=lower]"));
        put(X / 2, 2, 1, block("spruce_door[facing=north,half=upper]"));
        put(X / 2, 3, 1, trim);
        for (int x = X / 2 - 1; x <= X / 2 + 1; ++x)
            put(x, 3, 0, block(nameOf(stairs) + "[facing=south]"));
        if (variant == 0 && Y >= baseY + 4) {
            put(X / 2, baseY + 2, 1, glass);
            // Replace the tiles in one column, leaving no hole below the flue.
            int x = X - 1, z = Z - 2;
            for (int y = 1; y <= baseY + 3; ++y)
                put(x, y, z, block("bricks"));
            put(x, baseY + 4, z, block("brick_wall"));
        }
        for (int x : {1, X - 1}) {
            put(x, 1, 0, trim);
            put(x, 2, 0, lamp);
            for (int z = 2; z < Z - 1; ++z)
                put(x == 1 ? 0 : X, 1, z, noise(x, z) % 4 ? leaves : block("potted_poppy"));
        }
        furnish(2, X - 2, 2, Z - 2);
        if (baseY == 8) {
            for (int y = 1; y <= 4; ++y) {
                put(1, y, 2, trim);
                put(2, y, 2, block("ladder[facing=east]"));
            }
            put(X - 2, 5, 2, lamp);
        }
        int peak = baseY + (variant == 2 ? 1 : variant == 1 ? std::min(X, Z) / 2 : std::max(4, X / 2));
        part(" · Roof", {{0, baseY, 0}, {X, std::min(Y, peak), Z}});
    }

    void turret(int left, int front, int width, int depth, int top, int cap, bool corner) {
        int radius = (std::min(width, depth) - 1) / 2;
        int eave = top - (cap ? std::min(top - 4, radius + (cap == 2 ? 2 : 0)) : 1);
        int mid = width / 2;
        for (int x = 0; x < width; ++x)
            for (int z = 0; z < depth; ++z) {
                int dx = std::min(x, width - 1 - x), dz = std::min(z, depth - 1 - z);
                int edge = std::min(dx, dz);
                bool post = !dx && !dz;
                auto set = [&](int y, Id id) { put(left + x, y, front + z, id); };
                set(0, trim);
                for (int y = 1; y <= eave; ++y) {
                    if (!edge) {
                        bool pane =
                            !post && (dx ? (x - mid) % 4 == 0 : (z - depth / 2) % 4 == 0) && y % 4 >= 2;
                        if (post && radius >= 3 && y > 1 && y < eave - 1)
                            continue;
                        Id panel = pagoda && y > 3 ? block(kit.wall) : main;
                        if (pane)
                            panel = noise(x, z, y / 4) % 4 ? glass : block("yellow_stained_glass");
                        set(y, post || y == eave || y % 4 == 0 ? trim : panel);
                    } else if (dx == 1 && dz == 1 && radius >= 3) {
                        set(y, trim);
                    } else if (y == eave || (y % 4 == 0 && eave - y >= 3))
                        set(y, floor);
                }
                if (!cap && !edge && (post || (x + z) % 2 == 0))
                    set(top, post ? trim : main);
            }
        if (cap) {
            auto roof = roofOption({width, 1, depth}, stairs, trim, true);
            for (auto &[q, id] : roof.blocks)
                put(left + q.x, std::min(top, eave + q.y), front + q.z, q.y + eave > top ? trim : id);
        }
        for (int y = 1; y <= 2; ++y) {
            if (corner) {
                put(left + width - 1, y, front + std::max(2, depth / 2), 0);
                if (width == 3)
                    put(left + 2, y, front + 1, 0);
            } else
                put(left + mid, y, front, 0);
        }
        int ladderTop = cap ? (eave - 3) / 4 * 4 : eave;
        int rung = radius >= 3 ? 2 : 1;
        for (int y = 1; y <= ladderTop; ++y) {
            put(left + rung, y, front + depth - 1, main);
            put(left + rung, y, front + depth - 2, block("ladder[facing=north]"));
        }
        if (width >= 5 && depth >= 5) {
            put(left + width - 1 - rung, 1, front + depth - 2, lamp);
            if (!corner && eave >= 6) {
                for (int x : {mid - 1, mid + 1}) {
                    put(left + x, 1, front, trim);
                    put(left + x, 2, front, trim);
                    put(left + x, 3, front, accent);
                }
                put(left + mid, 3, front, block("sea_lantern"));
            }
        }
        if (cap == 2) {
            for (int y = eave + radius + 1; y <= top; ++y)
                put(left + mid, y, front + depth / 2, y == top ? block("gold_block") : trim);
            if (top - eave > radius)
                for (int i = 1; i <= std::min(3, radius); ++i)
                    put(left + mid + i, top, front + depth / 2, accent);
        }
    }

    void castle() {
        int side = std::clamp(std::min(X, Z) / 4, 3, 9);
        if (!(side % 2))
            --side;
        const int right = X + 1 - side, back = Z + 1 - side, mid = X / 2;
        const int height = std::clamp(Y / 3, 4, 10);
        int gate = X >= 22 ? 2 : 1;
        int span = std::min(X - 2 * side - 2, X / 2) / 2;
        int depth = std::min(Z - 2 * side - 2, Z / 3);
        int start = back - depth - 1;
        for (int x = 0; x <= X; ++x)
            for (int z = 0; z <= Z; ++z) {
                if ((x < side || x >= right) && (z < side || z >= back))
                    continue;
                int dx = std::abs(x - mid);
                int distance = std::min({x, X - x, z, Z - z});
                bool path = dx <= gate || std::abs(z - Z / 2) <= 1 || z <= side || z >= back - 1 ||
                            x == side - 1 || x == right || (z >= start && dx <= span);
                put(x, 0, z, path || distance < 2 ? block("stone_bricks") : block("grass_block"));
                if (distance >= 2) {
                    if (!path && (x == 2 || x == X - 2 || noise(x, z) % 17 == 0))
                        put(x, 1, z, noise(x, z) % 4 ? leaves : block("poppy"));
                    continue;
                }
                bool entry = z < 2 && dx <= gate;
                bool frame = z < 2 && dx == gate + 1;
                int along = z < 2 || z > Z - 2 ? dx : std::abs(z - Z / 2);
                bool buttress = along % 4 == 0;
                for (int y = 1; y <= height; ++y) {
                    if (entry && y <= height - 1 - (dx == gate))
                        continue;
                    bool slit = !entry && !frame && along % 4 == 2 && (y == 3 || (height >= 6 && y == 4));
                    put(x, y, z, slit ? glass : frame || buttress || y == height || y == 1 ? trim : main);
                }
                if (!distance && along % 2 == 0)
                    put(x, height + 1, z, buttress ? trim : main);
                if (frame) {
                    put(x, height + 1, z, trim);
                    put(x, height + 2, z, lamp);
                } else if (entry && dx < gate) {
                    put(x, height + 1, z, trim);
                    put(x, height + 2, z, dx ? accent : block("gold_block"));
                }
            }
        int watch = std::max(height + 2, Y - std::max(2, Y / 5));
        turret(0, 0, side, side, watch, variant, true);
        part(" · Corner tower", {{0, 0, 0}, {side - 1, watch, side - 1}},
             {{right, 0, 0}, {right, 0, back}, {0, 0, back}});
        // All doors face the inner court. Store the turns on the link so
        // later changes to the first tower keep the openings and stairs aligned.
        auto &tower = p.parts.last();
        for (int i = 0; i < 3; ++i) {
            tower.orientations[i] = i + 1;
            QHash<Id, Id> rotated;
            tower.source.each([&](Pos q) {
                if (!p.blocks.contains(q))
                    return;
                auto id = p.blocks.at(q);
                if (!rotated.contains(id))
                    rotated[id] = orientedState(id, i + 1);
                p.blocks[tower.copies.at(i) + orientedLocal(q, tower.source.size(), i + 1)] =
                    rotated.value(id);
            });
        }

        int cap = variant == 1 ? 0 : 2;
        turret(mid - span, start, span * 2 + 1, depth + 1, Y, cap, false);
        int eaves = pagoda ? 1 : 0;
        if (pagoda) {
            auto canopy = roofOption({span * 2 + 3, 1, depth + 3}, stairs, trim, true);
            for (int y = 4; y < Y - 1; y += 4)
                for (auto &[q, id] : canopy.blocks) {
                    if (q.y)
                        continue;
                    int x = mid - span - 1 + q.x, z = start - 1 + q.z;
                    if (!p.blocks.contains(
                            {std::clamp(x, mid - span, mid + span), y, std::clamp(z, start, start + depth)}))
                        continue;
                    bool tip =
                        (q.x == 0 || q.x == canopy.size.x - 1) && (q.z == 0 || q.z == canopy.size.z - 1);
                    put(x, y + tip, z, id);
                }
        }
        part(" · Keep",
             {{mid - span - eaves, 0, start - eaves}, {mid + span + eaves, Y, start + depth + eaves}});
        part(" · Gate", {{mid - gate - 1, 0, 0}, {mid + gate + 1, height + 2, 1}});
    }

    void market() {
        // Leave walkways between the stalls, including a continuous aisle at
        // the front. Repeated canopies stay linked even when the stock varies.
        const int columns = (X + 2) / 6, rows = (Z + 3) / 7;
        int x0 = (X + 2 - columns * 6) / 2, z0 = (Z + 3 - rows * 7) / 2;
        int baseY = std::min(Y - 1, 4);
        QList<Pos> copies;
        for (int x = 0; x <= X; ++x)
            for (int z = 0; z <= Z; ++z)
                put(x, 0, z, (x + z) % 5 ? main : trim);
        for (int i = 0; i < columns; ++i)
            for (int j = 0; j < rows; ++j) {
                int left = x0 + 6 * i, front = z0 + 7 * j;
                if (i || j)
                    copies.append({left, baseY, front});
                for (int x = 0; x < 5; ++x)
                    for (int z = 0; z < 5; ++z) {
                        bool post = (x == 0 || x == 4) && (z == 1 || z == 4);
                        if (post)
                            for (int y = 1; y < baseY; ++y)
                                put(left + x, y, front + z, trim);
                        int arch = variant == 0   ? (z > 0 && z < 4)
                                   : variant == 1 ? (x > 0 && x < 4)
                                                  : (z >= 2);
                        bool stripe = variant == 1 ? z % 2 : x % 2;
                        auto cloth = stripe ? block("white_wool") : accent;
                        put(left + x, baseY + arch, front + z, cloth);
                        if (arch && post)
                            put(left + x, baseY, front + z, trim);
                    }
                for (int x = 1; x <= 3; ++x) {
                    put(left + x, 1, front + 1, block("barrel[facing=north]"));
                    if (x == 2)
                        continue;
                    static const QString stock[]{"melon", "hay_block", "pumpkin", "bookshelf",
                                                 "potted_cornflower"};
                    put(left + x, 2, front + 1, block(stock[noise(left + x, front) % 5]));
                }
                put(left + 1, 1, front + 4, block("crafting_table"));
                put(left + 3, 1, front + 4, block("barrel[facing=up]"));
                put(left + 3, 2, front + 4, lamp);
            }
        part(" · Awning", {{x0, baseY, z0}, {x0 + 4, baseY + 1, z0 + 4}}, copies);
    }
    void garden() {
        int cx = X / 2, cz = Z / 2;
        int radius = std::min({cx - 1, cz - 1, variant == 1 ? 3 : 2});
        for (int x = 0; x <= X; ++x)
            for (int z = 0; z <= Z; ++z) {
                int dx = std::abs(x - cx), dz = std::abs(z - cz);
                bool path = !dx || !dz || (dx <= radius + 1 && dz <= radius + 1 && dx + dz <= 2 * radius + 1);
                int edge = std::min({x, z, X - x, Z - z});
                quint32 n = noise(x, z);
                put(x, 0, z, path ? main : block("grass_block"));
                if (dx <= radius && dz <= radius && variant != 2) {
                    bool rim = std::max(dx, dz) == radius;
                    put(x, 1, z, rim ? trim : block("water"));
                    if (!dx && !dz && variant == 0) {
                        // Keep the water below the rim even after a game tick.
                        put(x, 0, z, block("sea_lantern"));
                        if (radius > 1) {
                            put(x, 1, z, trim);
                            put(x, 2, z, block("water_cauldron[level=3]"));
                        }
                    }
                } else if (!path) {
                    static const QString flowers[]{"poppy", "blue_orchid", "oxeye_daisy", "allium",
                                                   "pink_tulip"};
                    if (!edge || (variant == 2 && (dx == radius + 1 || dz == radius + 1)))
                        put(x, 1, z, leaves);
                    else if (n % 4)
                        put(x, 1, z, block(flowers[n % 5]));
                }
            }
        if (variant == 2) {
            for (int x : {cx - radius, cx + radius})
                for (int z : {cz - radius, cz + radius}) {
                    put(x, 1, z, trim);
                    put(x, 2, z, lamp);
                }
            for (int x = cx - radius + 1; x < cx + radius; ++x)
                put(x, 1, cz + radius, block("spruce_stairs[facing=south]"));
        }
        if (Y >= 4 && X >= 10 && Z >= 10)
            for (int x : {2, X - 2})
                for (int z : {2, Z - 2}) {
                    int crown = std::min(Y - 1, 3 + int(noise(x, z) % 3));
                    for (int y = 1; y <= crown; ++y)
                        put(x, y, z, block(kit.leaves == "cherry_leaves" ? "cherry_log" : "oak_log"));
                    for (int a = -2; a <= 2; ++a)
                        for (int b = -2; b <= 2; ++b)
                            for (int c = -1; c <= 1; ++c)
                                if (a * a + b * b + c * c * 3 <= 5 && (a || b || c > 0))
                                    put(x + a, crown + c, z + b, leaves);
                }
        part(" · " + QString(variant == 0   ? "Fountain"
                             : variant == 1 ? "Pond"
                                            : "Plaza"),
             {{cx - radius, 0, cz - radius}, {cx + radius, 2, cz + radius}});
    }
    void entrance() {
        int pier = std::max(1, (X + 1) / 5);
        for (int x = 0; x <= X; ++x)
            for (int z = 0; z <= Z; ++z) {
                int edge = std::min(x, X - x);
                double d = std::abs(2. * x - X) / (X - 2. * pier);
                int spring = variant == 0   ? qRound(d * d * (Y - 3) / 2)
                             : variant == 1 ? qRound(d * (Y - 4))
                                            : 0;
                int lintel = std::max(3, Y - 1 - spring);
                put(x, 0, z, trim);
                for (int y = 1; y < Y; ++y) {
                    if (edge >= pier && y < lintel)
                        continue;
                    if (edge >= pier && variant == 1 && y > lintel + 1)
                        continue;
                    bool frame = edge == pier - 1 || y == lintel || !edge;
                    put(x, y, z, frame ? trim : main);
                }
                if (!edge)
                    put(x, Y, z, lamp);
                else if (edge >= pier &&
                         (variant == 0 || (variant == 1 && lintel == Y - 1) || (variant == 2 && x % 2)))
                    put(x, Y, z, x == X / 2 ? accent : main);
                else if (edge < pier)
                    put(x, Y, z, trim);
            }
    }
};

} // namespace

const QMap<QString, assist::GenerationSize> assist::generationSizes{
    {"house", {{7, 6, 7}, {13, 12, 11}}},  {"castle", {{13, 8, 13}, {31, 19, 27}}},
    {"tower", {{5, 7, 5}, {9, 16, 9}}},    {"market", {{5, 5, 5}, {13, 7, 7}}},
    {"interior", {{5, 3, 5}, {9, 5, 7}}},  {"garden", {{5, 3, 5}, {15, 8, 15}}},
    {"entrance", {{5, 5, 1}, {11, 9, 3}}}, {"floor", {{1, 1, 1}, {11, 1, 9}}},
    {"roof", {{3, 1, 3}, {11, 6, 9}}}};

void assist::generate(World &w, Box area, const QJsonObject &step) {
    auto kind = step.value("kind").toString();
    if (!generationSizes.contains(kind))
        fail("Choose a supported design type.");
    auto minimum = generationSizes.value(kind).minimum;
    if (!area.valid() || !legal(area.lo) || !legal(area.hi) || glm::any(glm::lessThan(area.size(), minimum)))
        fail("For a " + kind + ", select at least " + dims(minimum) + " blocks (X, Y, Z).");
    if (glm::any(glm::greaterThan(area.size(), Pos(128))))
        fail("Generate one section at a time, up to 128 blocks along each axis.");
    if (kind == "floor")
        area.hi.y = area.lo.y;
    Design d(area.size(), step);
    if (kind == "house")
        d.house();
    else if (kind == "castle")
        d.castle();
    else if (kind == "tower")
        d.turret(0, 0, d.X + 1, d.Z + 1, d.Y, d.variant, false);
    else if (kind == "market")
        d.market();
    else if (kind == "garden")
        d.garden();
    else if (kind == "entrance")
        d.entrance();
    else if (kind == "interior") {
        d.paving();
        d.furnish(1, d.X - 1, 1, d.Z - 1);
    } else if (kind == "floor")
        d.paving();
    else
        d.roof(0, false);

    auto &pattern = d.p;
    Box target(area.lo, area.lo + pattern.size - 1);
    if (!legal(target.hi))
        fail("The roof would extend beyond the project limits.");
    Box built;
    for (auto &[q, id] : pattern.blocks) {
        if (!target.has(area.lo + q))
            fail("Generated design exceeds its area.");
        built.add(q);
    }
    QList<Pos> remove;
    auto checkSpace = [&](const World &layer, bool survey) {
        for (const auto &entity : layer.entities.list)
            if (entityFootprint(entity).intersects(target))
                fail("Move or exclude the existing object before generating a design here.");
        layer.visit(target, [&](Pos p, Id) {
            if (survey && (w.get(p) || w.intent.clears(p)))
                return;
            if (kind == "interior" && p.y == target.lo.y) {
                pattern.blocks.erase(p - area.lo);
                return;
            }
            if (kind == "interior" && !pattern.blocks.contains(p - area.lo))
                return;
            if (survey || (kind != "roof" && kind != "floor") || !area.has(p) || w.tile(p))
                fail("Existing block at " + coords(p, ", ") +
                     ". Choose an empty location or adjust the selection.");
            if (!pattern.blocks.contains(p - area.lo))
                remove.append(p);
        });
    };
    checkSpace(w, false);
    if (auto site = siteContext(w))
        checkSpace(site->terrain, true);
    pattern.parts.prepend({d.title, built, {}});
    pattern.stamp(w, area.lo);
    // Erasing old roof cells never marks empty margins for site excavation.
    for (auto p : remove)
        w.put(p, 0);
}
