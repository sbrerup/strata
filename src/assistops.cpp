#include "assistops.h"
#include "assist.h"
#include "details.h"
#include "metadata.h"
#include "mix.h"
#include "parts.h"
#include "placement.h"
#include "planning.h"
#include "radial.h"
#include "site.h"

namespace assist {
using Object = QJsonObject;
using Array = QJsonArray;
namespace {
QSet<QString> blockIds(const QString &names) {
    const auto list = names.split(' ', Qt::SkipEmptyParts);
    return {list.cbegin(), list.cend()};
}
} // namespace

// Only standard decorative and structural materials. No coordinates in state strings,
// commands, containers, technical blocks, fluids or free-form metadata.
bool buildingMaterial(QString id) {
    if (id.startsWith("minecraft:"))
        id.remove(0, 10);
    static const auto plain = blockIds(QStringLiteral(
        "amethyst_block ancient_debris andesite bamboo_block bamboo_mosaic basalt blackstone "
        "bone_block bricks calcite chiseled_cinnabar chiseled_deepslate "
        "chiseled_polished_blackstone chiseled_quartz_block chiseled_red_sandstone "
        "chiseled_sandstone chiseled_sulfur chiseled_tuff cinnabar clay coal_block "
        "cobbled_deepslate cobblestone copper_block crimson_stem crying_obsidian "
        "cut_red_sandstone cut_sandstone dark_prismarine deepslate diamond_block diorite dirt "
        "emerald_block end_stone gilded_blackstone glass glass_pane glowstone gold_block granite "
        "grass_block honeycomb_block iron_block lapis_block moss_block mossy_cobblestone mud "
        "netherite_block netherrack obsidian packed_mud pale_moss_block polished_andesite "
        "polished_basalt polished_blackstone polished_cinnabar polished_deepslate "
        "polished_diorite polished_granite polished_sulfur polished_tuff prismarine purpur_block "
        "quartz_block raw_copper_block raw_gold_block raw_iron_block red_sandstone resin_block "
        "sandstone sea_lantern shroomlight smooth_basalt smooth_quartz smooth_red_sandstone "
        "smooth_sandstone smooth_stone snow_block stone stripped_bamboo_block "
        "stripped_crimson_stem stripped_warped_stem sulfur terracotta tinted_glass tuff "
        "warped_stem waxed_copper_block"));
    static const QStringList suffixes{"_bars",
                                      "_bricks",
                                      "_concrete",
                                      "_copper",
                                      "_fence",
                                      "_grate",
                                      "_hyphae",
                                      "_log",
                                      "_pillar",
                                      "_planks",
                                      "_slab",
                                      "_stained_glass",
                                      "_stained_glass_pane",
                                      "_stairs",
                                      "_terracotta",
                                      "_tiles",
                                      "_wall",
                                      "_wood",
                                      "_wool"};
    return blockRegistry().contains(id) &&
           (plain.contains(id) || std::ranges::any_of(suffixes, [&](auto &s) { return id.endsWith(s); }));
}
QString material(QString id) {
    if (id.startsWith("minecraft:"))
        id.remove(0, 10);
    if (!buildingMaterial(id))
        fail("Unsupported building material: " + id.left(80));
    return "minecraft:" + id;
}
QString shapeClass(const QString &id) {
    for (auto suffix : {"_slab", "_stairs", "_log", "_wood", "_fence", "_wall", "_pane", "_stem", "_hyphae",
                        "_pillar", "_bars", "_grate"})
        if (id.endsWith(suffix))
            return suffix;
    return "solid";
}

bool drawable(QString id) {
    if (id.startsWith("minecraft:"))
        id.remove(0, 10);
    if (id == "air" || buildingMaterial(id))
        return true;
    static const auto plain = blockIds(QStringLiteral(
        "allium azalea azure_bluet blue_ice blue_orchid bookshelf brown_mushroom bush cactus "
        "cactus_flower cake candle carved_pumpkin closed_eyeblossom coal_ore coarse_dirt cobweb "
        "copper_ore copper_torch copper_wall_torch cornflower crafting_table crimson_fungus "
        "crimson_nylium crimson_roots dandelion dead_bush deepslate_coal_ore deepslate_copper_ore "
        "deepslate_diamond_ore deepslate_emerald_ore deepslate_gold_ore deepslate_iron_ore "
        "deepslate_lapis_ore diamond_ore dirt_path dried_kelp_block dripstone_block emerald_ore "
        "end_rod fern firefly_bush flower_pot flowering_azalea gold_ore golden_dandelion gravel "
        "hanging_roots hay_block ice iron_ore ladder lantern lapis_ore lily_of_the_valley "
        "lily_pad mangrove_roots melon muddy_mangrove_roots mycelium nether_gold_ore "
        "nether_quartz_ore nether_sprouts nether_wart_block open_eyeblossom oxeye_daisy "
        "packed_ice pale_hanging_moss pink_petals podzol poppy pumpkin red_mushroom red_sand "
        "red_shrub rooted_dirt sand short_dry_grass short_grass snow soul_sand soul_soil "
        "soul_torch soul_wall_torch spore_blossom torch torchflower vine wall_torch warped_fungus "
        "warped_nylium warped_roots warped_wart_block wildflowers"));
    static const QStringList suffixes{
        "_bed",        "_candle",    "_carpet",  "_chain",  "_concrete_powder", "_coral_block", "_door",
        "_fence_gate", "_froglight", "_lantern", "_leaves", "_sapling",         "_trapdoor",    "_tulip"};
    return blockRegistry().contains(id) &&
           (plain.contains(id) || id.startsWith("potted_") ||
            std::ranges::any_of(suffixes, [&](auto &s) { return id.endsWith(s); }));
}

QString validatedState(QString name) {
    // The general block parser accepts imported and modded states. For model input,
    // reject malformed/duplicate properties and validate before interning anything.
    static const QRegularExpression syntax(
        R"(\A(?:minecraft:)?[a-z0-9_]+(?:\[[a-z0-9_]+=[a-z0-9_]+(?:,[a-z0-9_]+=[a-z0-9_]+)*\])?\z)");
    if (!syntax.match(name).hasMatch() || name.count('=') != properties(name).size())
        fail("Use a block ID with optional unique properties, e.g. oak_stairs[facing=west,half=top].");
    if (!name.startsWith("minecraft:"))
        name.prepend("minecraft:");
    if (name == "minecraft:air")
        return name;
    auto problem = stateProblem(name);
    if (!problem.isEmpty())
        fail(problem + " for " + base(name) + ". Use lookup_blocks for allowed values.");
    return state(name, properties(name));
}

BlockFilter::BlockFilter(QString query) {
    if (query.contains('[') || query.contains(']')) {
        query = validatedState(query);
        required = properties(query);
        query = base(query);
    }
    id = query.contains(':') ? query : "minecraft:" + query;
}

bool BlockFilter::matches(Id block) {
    if (auto i = cache.constFind(block); i != cache.cend())
        return i.value();
    bool hit = base(nameOf(block)) == id;
    if (hit && !required.empty()) {
        const auto actual = stateDefaults(block);
        for (auto [key, value] : required.asKeyValueRange())
            hit &= actual.value(key) == value;
    }
    cache.insert(block, hit);
    return hit;
}

Object editDetail(World &w, const World &source, Map<Tag> &reviewed, Box &area, const Object &step) {
    const Pos p = position(step["at"]);
    auto prior = w.tile(p);
    auto expected = reviewed.contains(p) ? &reviewed.at(p) : source.tile(p);
    auto id = w.get(p);
    if (!expected || !prior || *prior != *expected || id != source.get(p))
        fail("Choose an existing, unmoved design detail. Use read_region with details=true.");
    if (isProtected(siteContext(w).get(), p))
        fail("Protected cell at " + coords(p, ", ") + ".");
    auto type = editableTileType(id);
    if (type.isEmpty() || (prior->text("id") != type && prior->text("id") != "minecraft:" + type))
        fail("Unsupported block data. Inspect this detail in Strata.");
    Tag edited = *prior;
    Object result{{"at", point(p)}, {"block", nameOf(id)}};
    if (step.contains("text")) {
        if (!type.endsWith("sign"))
            fail("Choose a sign for a line edit.");
        const auto side = step["side"].toString("front"), key = side + "_text";
        const auto line = step["line"].toInt();
        const auto value = step["text"].toString();
        static const QRegularExpression control(R"([\p{Cc}\p{Cf}\p{Zl}\p{Zp}])");
        if (control.match(value).hasMatch())
            fail("Use a single line of plain text.");
        if (!signMessages(edited, key).type)
            fail("Choose a sign face that already has four lines.");
        auto &message = edited[key]["messages"].list.at(line - 1);
        auto &text = message.type == 8 ? message : message["text"];
        if (text.type != 8 || text.str.size() > 128 || control.match(text.str).hasMatch())
            fail("Use the detail panel for this sign.");
        result["side"] = side;
        result["line"] = line;
        result["before"] = text.str;
        result["after"] = value;
        text.str = value; // Preserve the component's style and all other lines.
    } else {
        const auto capacity = storageCapacity(type);
        if (!capacity)
            fail("Choose a storage block for a stock edit.");
        const auto slot = step["slot"].toInt();
        const auto quantity = step["quantity"].toInt();
        const auto index = storageSlots(edited, capacity).value(slot, -1);
        if (index < 0)
            fail("Choose an occupied slot. Slots start at zero.");
        auto &stack = edited["Items"].list.at(index);
        auto item = step["item"].toString();
        if (!item.contains(':'))
            item.prepend("minecraft:");
        if (!item.startsWith("minecraft:") || stack.text("id") != item || !stack.at("Slot").type)
            fail("The requested item does not match that slot. Check the current stock.");
        auto &components = stack.at("components");
        if (components.at("minecraft:max_stack_size").type || components.at("max_stack_size").type ||
            stack.at("tag").type)
            fail("Use the detail panel for custom stack limits or legacy stock.");
        if (quantity > stackLimit(item))
            fail(QString("%1 stacks to %2. Reduce the count.").arg(item).arg(stackLimit(item)));
        result["item"] = item;
        result["slot"] = slot;
        result["before"] = stack.value("count", 1);
        result["after"] = quantity;
        stack["count"] = quantity;
    }
    if (result["before"] == result["after"])
        fail("The detail already has that value.");
    w.put(p, id, &edited);
    reviewed[p] = std::move(edited);
    w.selection = area = Box(p, p);
    return result;
}

Id drawingBlock(QString name) {
    name = validatedState(name);
    if (!drawable(base(name)))
        fail("Unsupported drawing block " + base(name).left(80) +
             ". Use lookup_blocks to find a building block.");
    if (name == "minecraft:air")
        return 0;
    return placementDefault(block(name));
}

namespace {
constexpr int maxCells = 2000000;
// A single long diagonal can allocate thousands of almost-empty 16³ sections
// even when its block count is small. Bound that cost for interactive previews.
constexpr size_t maxSections = 8192;

void limit(Box area, int multiplier = 1) {
    if (!area.valid() || !legal(area.lo) || !legal(area.hi) || area.volume() * multiplier > maxCells)
        fail("Use at most two million cells per drawing or copy step within ±30 million.");
}
void sectionBudget(const World &w, Pos p) {
    if (w.active->changes.size() >= maxSections && !w.active->changes.contains(section(p)))
        fail("Drawing is too spread out. Work within 8,192 edited sections per proposal.");
}

void clearSpace(const World &w, const Survey *site, Pos p) {
    if (siteBlock(w, site, p))
        fail("Occupied cell at " + coords(p, ", ") + ". Choose empty space or adjust the design.");
}

struct Brush {
    World &w;
    SurveyRef site;
    bool overwrite;
    int placed = 0, erased = 0, paired = 0;
    Box touched = {};
    void put(Pos p, Id id, bool removePartner = true) {
        if (!legal(p))
            fail("Both halves must fit within ±30 million.");
        auto old = w.get(p);
        if (!id && !old) {
            if (siteBlock(w, site.get(), p))
                fail("Air cannot erase the survey at " + coords(p, ", ") +
                     ". Edit site instructions in Strata.");
            return;
        }
        if (old == id || (old && id && resolvedState(old) == resolvedState(id)))
            return;
        if (w.tile(p))
            fail("This drawing would remove block data at " + coords(p, ", ") + ".");
        if (isProtected(site.get(), p))
            fail("Protected cell at " + coords(p, ", ") + ".");
        if (id && !overwrite && siteBlock(w, site.get(), p))
            fail("Occupied cell at " + coords(p, ", ") +
                 ". Move the drawing or set overwrite to replace blocks.");
        if (site && site->terrain.tile(p) && !old)
            fail("This drawing would cover survey block data at " + coords(p, ", ") + ".");
        // Match the native brush. Replacing a door or bed removes its other
        // half only if it still matches, with the same protection checks.
        if (old && removePartner) {
            const auto pair = partner(old);
            const auto other = p + pair.offset;
            if (pair.other && w.get(other) && resolvedState(w.get(other)) == pair.other) {
                put(other, 0, false);
                ++paired;
            }
        }
        sectionBudget(w, p);
        w.put(p, id);
        touched.add(p);
        id ? ++placed : ++erased;
    }
};

void pattern(Brush &brush, Box &area, const Object &s) {
    const auto origin = position(s["origin"]);
    QList<Id> palette;
    for (auto v : s["palette"].toArray())
        palette << drawingBlock(v.toString());
    auto layers = s["layers"].toArray();
    const int depth = layers.first().toArray().size();
    const int width = layers.first().toArray().first().toString().size();
    area = Box(origin, origin + Pos(width, layers.size(), depth) - 1);
    limit(area);
    for (int y = 0; y < layers.size(); ++y) {
        auto rows = layers.at(y).toArray();
        if (rows.size() != depth)
            fail(QString("Pattern layer %1 needs %2 rows, got %3. Pad with dots to skip cells.")
                     .arg(y + 1)
                     .arg(depth)
                     .arg(rows.size()));
        for (int z = 0; z < depth; ++z) {
            auto row = rows.at(z).toString();
            if (row.size() != width)
                fail(
                    QString("Pattern layer %1, row %2 needs %3 columns, got %4. Pad with dots to skip cells.")
                        .arg(y + 1)
                        .arg(z + 1)
                        .arg(width)
                        .arg(row.size()));
            for (int x = 0; x < width; ++x) {
                if (row.at(x) == '.')
                    continue;
                auto index = symbols.indexOf(row.at(x));
                if (index < 0 || index >= palette.size())
                    fail(QString("No palette entry for '%1' at %2. Use A for the first, B for the second or "
                                 ". to skip.")
                             .arg(row.at(x))
                             .arg(coords(origin + Pos(x, y, z), ", ")));
                brush.put(origin + Pos(x, y, z), palette.at(index));
            }
        }
    }
}

Object draw(World &w, Box &area, const Object &s) {
    Brush brush{w, siteContext(w), s["overwrite"].toBool()};
    if (s["op"] == "pattern")
        pattern(brush, area, s);
    else {
        const auto id = drawingBlock(s["block"].toString());
        const auto pair = partner(id);
        const auto kind = s["shape"].toString("box");
        Set pairedCells;
        auto put = [&](Pos p) {
            if (pair.other && (!pairedCells.insert(p).second || !pairedCells.insert(p + pair.offset).second))
                fail("Doors and beds need two distinct cells each.");
            brush.put(p, id);
            if (pair.other) {
                brush.put(p + pair.offset, pair.other);
                area.add(p + pair.offset);
            }
        };
        if (s.contains("points")) {
            for (auto key : {"area", "shape", "axis", "hollow"})
                if (s.contains(key))
                    fail("Use points alone or draw a shape in an area.");
            for (auto v : s["points"].toArray()) {
                auto p = position(v);
                area.add(p);
                put(p);
            }
        } else {
            if (s.contains("axis") && kind != "cylinder")
                fail("Only cylinder takes an axis.");
            if (pair.other && area.volume() != 1)
                fail("Place doors and beds at points or one cell. The other half is added automatically.");
            if (kind == "line") {
                if (!s.contains("area") || s.contains("hollow"))
                    fail("A line needs an explicit area with its two endpoints and no hollow option.");
                const auto endpoints = s["area"].toArray();
                if (area.volume() == 1)
                    put(area.lo);
                else
                    line(position(endpoints.at(0)), position(endpoints.at(1)), put);
            } else {
                limit(area);
                auto tool = kind == "box" ? Tool::Box : kind == "cylinder" ? Tool::Cylinder : Tool::Sphere;
                shape(area, tool, s["hollow"].toBool(), put, QString("xyz").indexOf(s["axis"].toString("y")));
            }
        }
    }
    if (brush.touched.valid()) {
        area.add(brush.touched.lo);
        area.add(brush.touched.hi);
    }
    if (s.contains("part")) {
        auto source = partArea(w, s["part"].toString());
        if (!source.has(area.lo) || !source.has(area.hi))
            fail("Keep all cells, including paired halves, inside the source part at " +
                 coords(source.lo, ", ") + " to " + coords(source.hi, ", ") + ".");
    }
    Object result{{"placed", brush.placed}, {"erased", brush.erased}};
    if (brush.paired)
        result["paired_erased"] = brush.paired;
    if (s.contains("name")) {
        if (!brush.placed)
            fail("Draw at least one new block to create a named part.");
        auto name = s["name"].toString().trimmed();
        w.parts.append({name, area, {}});
        validateParts(w.parts);
        result["part"] = name;
    }
    w.selection = area;
    return result;
}

// Copies use the editor's orientation and connection rules. A model can repeat
// geometry, never duplicate payloads or introduce clear instructions by copying.
void copySource(const World &w, Box area, int copies) {
    limit(area, copies);
    for (const auto &entity : w.entities.list)
        if (entityFootprint(entity).intersects(area))
            fail("Exclude furnishings from the copy source.");
    w.visit(area, [&](Pos p, Id id) {
        if (w.tile(p))
            fail("Exclude block data at " + coords(p, ", ") + " from the copy source.");
        const auto pair = partner(id);
        if (pair.other && !area.has(p + pair.offset))
            fail("Include both halves of the door or bed at " + coords(p, ", ") + ".");
    });
}
Object copy(World &w, Box area, const Object &s) {
    const bool relative = s.contains("offset");
    const int count = s["count"].toInt(1);
    if (relative == s.contains("origin") || (!relative && count != 1))
        fail("Give one destination origin or a repeat offset and optional count.");
    const bool linked = s["linked"].toBool();
    int index = editSource(w, area, s);
    if (s.contains("name") && (!linked || index >= 0))
        fail("Use name only to create a new linked source. Existing parts keep their names.");
    copySource(w, area, count);
    Pattern pattern;
    pattern.copy(w, area);
    if (pattern.blocks.empty())
        fail("Select some design blocks to copy.");
    if (linked && !pattern.intent.empty())
        fail("Exclude placement instructions from a linked copy.");
    pattern.intent = {};
    const auto mirror = s["mirror"] == "x" ? 4 : s["mirror"] == "z" ? 6 : 0;
    const int orientation = composeOrientation(s["turns"].toInt(), mirror);
    // Use the canonical Parts transform even for a Z mirror so explicit
    // default states on the stamped cells match the result of a refresh.
    if (orientation & 4)
        pattern.transform(Transform::MirrorX);
    for (int n = 0; n < (orientation & 3); ++n)
        pattern.transform(Transform::Rotate);
    if (linked && index < 0) {
        index = w.parts.size();
        w.parts.append({s["name"].toString("Part " + QString::number(index + 1)).trimmed(), area, {}});
    }
    auto site = siteContext(w);
    const auto offset = relative ? position(s["offset"]) : position(s["origin"]) - area.lo;
    Box extent;
    for (int i = 1; i <= count; ++i) {
        auto destination = glm::i64vec3(area.lo) + glm::i64vec3(offset) * glm::i64(i);
        if (glm::any(glm::greaterThan(glm::abs(destination), glm::i64vec3(30000000))))
            fail("Copy exceeds the project limits.");
        const Pos to(destination);
        Box target(to, to + pattern.size - 1);
        limit(target);
        if (linked) {
            target.each([&](Pos p) { clearSpace(w, site.get(), p); });
            auto &part = w.parts[index];
            if (orientation)
                part.orientations[part.copies.size()] = orientation;
            part.copies.append(to);
        } else {
            for (const auto &[p, id] : pattern.blocks)
                clearSpace(w, site.get(), to + p);
        }
        if (w.active->changes.size() + pattern.blocks.size() >= maxSections) {
            Set sections;
            for (const auto &[p, id] : pattern.blocks) {
                auto key = section(to + p);
                if (!w.active->changes.contains(key))
                    sections.insert(key);
                if (w.active->changes.size() + sections.size() > maxSections)
                    fail("Copy is too spread out. Choose fewer copies or a smaller region.");
            }
        }
        pattern.stamp(w, to);
        extent.add(target.lo);
        extent.add(target.hi);
    }
    Object result{{"count", count}, {"destination", bounds(extent)}, {"linked", linked}};
    if (linked) {
        validateParts(w.parts);
        result["part"] = w.parts.at(index).name;
    }
    w.selection = extent;
    return result;
}

Object transform(World &w, Box area, const Object &s) {
    if (s.contains("origin") && s.contains("offset"))
        fail("Move by offset or to an origin, not both.");
    if (!s.contains("origin") && !s.contains("offset") && !s.contains("mirror") && !s["turns"].toInt())
        fail("Supply a move, mirror or quarter turns.");
    copySource(w, area, 1);
    for (const auto &part : std::as_const(w.parts)) {
        if (part.copies.isEmpty())
            continue;
        for (int i = -1; i < part.copies.size(); ++i) {
            const auto b = part.occurrence(i);
            if (area.intersects(b) && !(area.has(b.lo) && area.has(b.hi)))
                fail("Include the entire linked region of " + part.name + " to move it.");
        }
    }
    Pattern pattern;
    pattern.copy(w, area);
    if (pattern.blocks.empty())
        fail("Select some design blocks to move.");
    if (!pattern.intent.empty())
        fail("Exclude placement instructions from the region to move.");
    // Work on the proposal's private world. Clearing the source before the
    // collision check permits overlapping moves without losing any cells.
    for (const auto &[p, id] : pattern.blocks)
        w.put(area.lo + p, 0);
    const int source = editSource(w, area, s);
    const auto original = area;
    const auto originalParts = w.parts;
    auto checkMembers = [&] {
        // A reoriented rectangle may momentarily include a neighboring
        // selection. Never carry unrelated part metadata into the next move.
        for (int i = 0; i < w.parts.size(); ++i) {
            const auto &part = w.parts.at(i);
            for (int j = -1; j < part.copies.size(); ++j) {
                auto before = originalParts.at(i).occurrence(j), now = part.occurrence(j);
                if (area.has(now.lo) && area.has(now.hi) &&
                    !(original.has(before.lo) && original.has(before.hi)))
                    fail("The transform would also move " + part.name + ". Move to clear space first.");
            }
        }
    };
    auto turn = [&](Transform t) {
        checkMembers();
        const auto shift = transformOffset(w, area, t, source);
        transformParts(w, area, t, shift);
        pattern.transform(t);
        area = Box(area.lo + shift, area.lo + shift + pattern.size - 1);
        limit(area);
    };
    if (s.contains("mirror"))
        turn(s["mirror"] == "x" ? Transform::MirrorX : Transform::MirrorZ);
    for (int i = 0; i < s["turns"].toInt(); ++i)
        turn(Transform::Rotate);
    Pos destination = area.lo;
    if (s.contains("origin"))
        destination = position(s["origin"]);
    if (s.contains("offset"))
        destination += position(s["offset"]);
    Box target(destination, destination + pattern.size - 1);
    limit(target);
    if (destination != area.lo) {
        checkMembers();
        moveParts(w, area, destination - area.lo);
    }
    const auto site = siteContext(w);
    for (const auto &[p, id] : pattern.blocks)
        clearSpace(w, site.get(), destination + p);
    pattern.stamp(w, destination, false, false);
    w.selection = target;
    return {{"moved", qint64(pattern.blocks.size())}, {"destination", bounds(target)}};
}

Object radial(World &w, Box area, const Object &s) {
    RadialOptions options{area};
    options.axis = QString("xyz").indexOf(s["axis"].toString("y"));
    options.total = s["count"].toInt(4);
    if (options.total != 2 && options.total != 4)
        fail("Use a radial count of 2 or 4 including the original.");
    options.linked = s["linked"].toBool();
    if (options.linked)
        options.sourceIndex = editSource(w, area, s);
    for (int i = 0; i < 3; ++i)
        options.pivotTwice[i] = int(2 * s["pivot"].toArray().at(i).toDouble());
    copySource(w, area, options.total - 1);
    auto plan = radialPlan(w, options);
    if (!plan.intent.empty())
        fail("Exclude placement instructions from a radial copy.");
    if (auto site = siteContext(w))
        for (const auto &cell : plan.writes)
            clearSpace(w, site.get(), cell.pos);
    plan.stamp(w);
    Object result{{"count", options.total}, {"destination", bounds(plan.extent)}, {"shared", plan.shared}};
    if (plan.linked)
        result["part"] = plan.linked->name;
    return result;
}
Object mix(World &w, Box area, const Object &s) {
    auto values = s["palette"].toArray(), weights = s["weights"].toArray();
    if (values.size() > 9 || (!weights.isEmpty() && values.size() != weights.size()))
        fail("Choose 1–9 palette entries with one weight each or omit weights.");
    auto from = material(s["from"].toString());
    MaterialMix mix;
    mix.source = block(from);
    mix.seed = s["seed"].toInt(1);
    for (int i = 0; i < values.size(); ++i) {
        auto value = material(values.at(i).toString());
        if (shapeClass(from) != shapeClass(value))
            fail("Match the source block shape in every material mix entry.");
        mix.items[i] = block(value);
        mix.weights[i] = weights.at(i).toInt(1);
    }
    auto result = runMix(w, area, mix, true);
    if (!result.changed)
        fail("The mix changes no cells. Check the source material, region and weights.");
    Array counts;
    for (int i = 0; i < values.size(); ++i)
        counts.append(result.counts[i]);
    w.selection = area;
    return {{"changed", result.changed}, {"skipped", result.protectedCells}, {"counts", counts}};
}

// Replicate just this step. A full Parts refresh could overwrite unrelated
// hand edits. Preflight each copy as a unit so exceptions cannot split a bed,
// door or motif. Compare against the state before this step, including changes
// made by earlier steps in the same plan.
void repeatEdit(World &w, const World &before, Box area, const Part &part, Object &result) {
    QList<Pos> changed;
    auto add = [&](Pos p) {
        if ((changed.size() + 1) * (part.copies.size() + 1) > maxCells)
            fail("Edit at most two million cells including linked copies.");
        changed.append(p);
    };
    before.visit(area, [&](Pos p, Id id) {
        if (w.get(p) != id)
            add(p);
    });
    w.visit(area, [&](Pos p, Id) {
        if (!before.get(p))
            add(p);
    });
    std::ranges::sort(changed,
                      [](Pos a, Pos b) { return std::tie(a.y, a.z, a.x) < std::tie(b.y, b.z, b.x); });
    auto site = siteContext(w);
    int updated = 0, skippedCopies = 0;
    Array conflicts;
    for (int i = 0; i < part.copies.size(); ++i) {
        const auto orientation = part.orientations.value(i);
        const auto exceptions = part.overrides.value(i);
        auto destination = [&](Pos p) {
            return part.copies.at(i) + orientedLocal(p - part.source.lo, part.source.size(), orientation);
        };
        auto conflict = [&](Pos p) -> QString {
            Pos q = destination(p);
            for (auto box : exceptions)
                if (box.has(q - part.copies.at(i)))
                    return "exception";
            if (isProtected(site.get(), q))
                return "protected";
            if (w.tile(q))
                return "block data";
            if (!w.get(q) && site && site->terrain.get(q))
                return "survey";
            if (w.intent.clears(q))
                return "clear instruction";
            auto expected = orientedState(before.get(p), orientation);
            auto actual = w.get(q);
            if (expected != actual && !matchesCopyState(resolvedState(actual), resolvedState(expected)))
                return "different block";
            return {};
        };
        bool skip = false;
        for (auto p : std::as_const(changed)) {
            auto reason = conflict(p);
            if (!reason.isEmpty()) {
                if (conflicts.size() < 8)
                    conflicts.append(
                        Object{{"copy_index", i}, {"at", point(destination(p))}, {"reason", reason}});
                ++skippedCopies;
                skip = true;
                break;
            }
        }
        if (skip)
            continue;
        for (auto p : std::as_const(changed)) {
            auto q = destination(p);
            sectionBudget(w, q);
            w.put(q, orientedState(w.get(p), orientation));
            ++updated;
        }
    }
    result["source"] = changed.size();
    result["linked"] = updated;
    result["skipped"] = result.value("skipped").toInteger() + skippedCopies * changed.size();
    if (skippedCopies) {
        result["skipped_copies"] = skippedCopies;
        result["conflicts"] = conflicts;
    }
}
} // namespace

Object nativeEdit(World &w, Box &area, const Object &step) {
    const auto op = step["op"].toString();
    if (op == "draw" || op == "pattern" || op == "mix") {
        auto edit = [&] { return op == "mix" ? mix(w, area, step) : draw(w, area, step); };
        if (!step["linked"].toBool())
            return edit();
        const auto index = partIndex(w, step["part"].toString());
        if (w.parts.at(index).copies.isEmpty())
            fail("Choose a source part with linked copies.");
        auto before = metadata::snapshot(w);
        auto result = edit();
        repeatEdit(w, before, area, before.parts.at(index), result);
        return result;
    }
    if (op == "copy")
        return copy(w, area, step);
    if (op == "transform")
        return transform(w, area, step);
    if (op == "radial")
        return radial(w, area, step);
    fail("Unknown native edit.");
}
} // namespace assist
