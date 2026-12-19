#include "style.h"
#include "details.h"
#include "editor.h"
#include "metadata.h"
#include "parts.h"
#include "placement.h"
#include "planning.h"

namespace {
const QStringList roles{"Wall", "Floor", "Trim", "Stairs", "Weather", "Leaves"};
const QStringList defaults{"stone_bricks",  "spruce_planks",      "dark_oak_log",
                           "spruce_stairs", "mossy_stone_bricks", "oak_leaves[persistent=true]"};
enum Kind { House, Facade, Gable, Hip, Arch, Vault, Dome, Straight, Spiral, Tree };
const QStringList kinds{"House", "Façade", "Gabled roof",     "Hip roof",      "Arch",
                        "Vault", "Dome",   "Straight stairs", "Spiral stairs", "Tree"};
enum Action { Capture, Build, Revise, Detach };

struct Kit {
    Tag data;
    Id wall, floor, trim, stairs, weather, leaves;
    Pattern bay;
    int amount, minY, maxY, minimumFaces;
    QString adjacent;
    bool weighted;
    explicit Kit(Tag t) : data(std::move(t)) {
        auto material = [&](int i) {
            auto id = block(data.text(roles[i]));
            if (!id || !stateProblem(id).isEmpty())
                fail("Choose a valid block for " + roles[i] + ".");
            return id;
        };
        wall = material(0);
        floor = material(1);
        trim = material(2);
        stairs = material(3);
        weather = material(4);
        leaves = material(5);
        if (!base(nameOf(stairs)).endsWith("_stairs"))
            fail("Select a stair block for the roof and steps.");
        if (!base(nameOf(leaves)).endsWith("_leaves"))
            fail("Select leaves for tree foliage.");
        auto props = stateDefaults(leaves);
        props["persistent"] = "true";
        leaves = block(state(nameOf(leaves), props));
        amount = std::clamp(data.value("Amount"), 0, 100);
        // Missing fields preserve the original seeded falloff for older kits.
        minY = data.value("MinY");
        maxY = data.value("MaxY", 127);
        minimumFaces = data.value("MinFaces");
        weighted = data.value("Weighted", 1);
        adjacent = data.text("Adjacent");
        if (minY < 0 || maxY > 127 || minY > maxY || minimumFaces < 0 || minimumFaces > 6)
            fail("Choose a valid weathering height range and exposure.");
        if (!adjacent.isEmpty()) {
            if (adjacent.startsWith("minecraft:"))
                adjacent.remove(0, 10);
            if (!blockRegistry().contains(adjacent) || adjacent == "air")
                fail("Choose a nearby block from the list or clear the field.");
            adjacent.prepend("minecraft:");
        }
        if (data.at("Bay").type) {
            auto size = metadata::point(data.at("BaySize"));
            if (size.x < 1 || size.y < 1 || size.x > 32 || size.y > 32 || size.z != 1)
                fail("Invalid kit panel dimensions.");
            auto saved = loadProjectBytes(data.at("Bay").bytes);
            bay.copy(saved, Box({}, size - 1));
            if (!bay.entities.list.empty() || !bay.intent.empty() || bay.blocks.empty())
                fail("Invalid façade panel.");
        }
    }
};

void capturePanel(Tag &kit, const World &w, Box area) {
    auto s = area.size();
    if (!area.valid() || s.y > 32 || std::max(s.x, s.z) > 32 || std::min(s.x, s.z) != 1)
        fail("Select a one-block-deep wall or window up to 32 blocks wide and tall.");
    Pattern pattern;
    pattern.copy(w, area);
    if (pattern.blocks.empty() || !pattern.entities.list.empty())
        fail("Select a panel with blocks and no free entities.");
    pattern.intent = {};
    if (s.z != 1)
        pattern.transform(Transform::Rotate);
    World panel;
    pattern.stamp(panel, {});
    kit["Bay"] = metadata::blob(projectBytes(panel));
    kit["BaySize"] = metadata::point(pattern.size);
}

quint32 noise(Pos p, quint32 seed) {
    quint32 x = quint32(PosHash{}(p)) ^ seed;
    x ^= x >> 16;
    x *= 0x7feb352dU;
    x ^= x >> 15;
    x *= 0x846ca68bU;
    return x ^ (x >> 16);
}

struct Recipe {
    int kind;
    Pos size;
    int seed;
    Tag save(QString part) const {
        Tag t;
        t["Part"] = part;
        t["Shape"] = kind;
        t["Size"] = metadata::point(size);
        t["Seed"] = seed;
        return t;
    }
    static Recipe read(const Tag &t) {
        Recipe r{t.value("Shape"), metadata::point(t.at("Size")), t.value("Seed")};
        auto s = r.size;
        if (r.kind < 0 || r.kind >= kinds.size() || s.x < 3 || s.y < 3 || s.z < 3 || s.x > 96 || s.y > 64 ||
            s.z > 96)
            fail("Invalid saved style rule.");
        return r;
    }
};

Pattern generate(const Kit &kit, Recipe rule, int *weathered = nullptr) {
    const auto [width, height, depth] = std::tuple(rule.size.x, rule.size.y, rule.size.z);
    const int kind = rule.kind;
    Pattern result;
    result.size = rule.size;
    auto put = [&](int x, int y, int z, Id id) {
        Pos p{x, y, z};
        result.tiles.erase(p);
        if (id)
            result.blocks[p] = id;
        else
            result.blocks.erase(p);
    };
    auto stair = [&](QString dir) {
        auto props = stateDefaults(kit.stairs);
        props["facing"] = dir;
        props["half"] = "bottom";
        props["shape"] = "straight";
        return block(state(nameOf(kit.stairs), props));
    };
    auto panel = [&](int length, bool entry) {
        Pattern wall;
        wall.size = {length, height, 1};
        for (int x = 0; x < length; x++)
            for (int y = 1; y < height; y++) {
                bool post = x == 0 || x == length - 1 || y == height - 1;
                wall.blocks[{x, y, 0}] = post ? kit.trim : kit.wall;
            }
        int span = kit.bay.size.x;
        if (span && (kit.bay.size.y > height - 2 || span > length - 2))
            fail("The wall is too small for this kit's panel. Increase the height or footprint.");
        auto repeat = [&](int start, int end) {
            int count = (end - start + 1) / (span + 1);
            int left = start + (end - start - count * (span + 1) + 1) / 2;
            for (int i = 0; i < count; i++, left += span + 1) {
                if (!span) {
                    if (i % 3 == 1)
                        wall.blocks[{left, std::max(1, height / 2), 0}] = block("glass");
                    continue;
                }
                Pos origin{left, 1 + (height - 2 - kit.bay.size.y) / 2, 0};
                Box({}, kit.bay.size - 1).each([&](Pos p) {
                    auto found = kit.bay.blocks.find(p);
                    if (found == kit.bay.blocks.end())
                        wall.blocks.erase(origin + p);
                    else
                        wall.blocks[origin + p] = found->second;
                    if (auto t = kit.bay.tiles.find(p); t != kit.bay.tiles.end())
                        wall.tiles[origin + p] = t->second;
                });
            }
        };
        if (entry) {
            int door = length / 2;
            repeat(1, door);
            repeat(door + 1, length - 1);
            wall.blocks[{door, 1, 0}] = block("oak_door[facing=north,half=lower]");
            wall.blocks[{door, 2, 0}] = block("oak_door[facing=north,half=upper]");
        } else
            repeat(1, length - 1);
        return wall;
    };
    if (kind == House || kind == Facade) {
        if (width < 5 || height < 4 || (kind == House && depth < 5))
            fail("Use at least 5 blocks across and 4 blocks high.");
        int length = kind == House ? depth : 1;
        result.size.z = length;
        for (int x = 0; x < width; x++)
            for (int z = 0; z < length; z++)
                put(x, 0, z, kit.floor);
        for (int turn = 0; turn < (kind == House ? 4 : 1); turn++) {
            auto wall = panel(turn % 2 ? depth : width, kind == House && turn == 0);
            for (int i = 0; i < turn; i++)
                wall.transform(Transform::Rotate);
            Pos origin{turn == 1 ? width - 1 : 0, 0, turn == 2 ? depth - 1 : 0};
            for (auto &[p, id] : wall.blocks)
                result.blocks[p + origin] = id;
            for (auto &[p, t] : wall.tiles)
                result.tiles[p + origin] = t;
        }
    }
    if (kind == House || kind == Gable || kind == Hip) {
        int baseY = kind == House ? height : 0;
        bool hip = kind == Hip || (kind == House && (rule.seed & 1));
        const Id steps[]{stair("east"), stair("west"), stair("south"), stair("north")};
        int peak = 0;
        for (int z = 0; z < depth; z++)
            for (int x = 0; x < width; x++) {
                int distance[]{x, width - 1 - x, z, depth - 1 - z};
                auto side = std::min_element(distance, distance + (hip ? 4 : 2)) - distance;
                int rise = distance[side];
                peak = std::max(peak, rise);
                bool ridge = (x * 2 == width - 1 && rise == x) || (hip && z * 2 == depth - 1 && rise == z);
                if (kind == House && (z == 0 || z == depth - 1))
                    for (int y = 0; y < rise; y++)
                        put(x, baseY + y, z, y == rise - 1 ? kit.trim : kit.wall);
                auto id = ridge ? kit.trim : steps[side];
                // At a hip the two eaves meet as a single outside stair corner.
                if (hip && !ridge &&
                    std::min(distance[0], distance[1]) == std::min(distance[2], distance[3])) {
                    auto props = stateDefaults(id);
                    props["shape"] = (x == rise) == (z == rise) ? "outer_right" : "outer_left";
                    id = block(state(nameOf(id), props));
                }
                put(x, baseY + rise, z, id);
            }
        result.size.y = baseY + peak + 1;
    } else if (kind == Arch || kind == Vault || kind == Dome) {
        result.size.z = kind == Arch ? 1 : depth;
        auto inside = [&](int x, int y, int z) {
            auto a = (2. * x + 1 - width) / width, b = (y + .5) / height,
                 c = kind == Dome ? (2. * z + 1 - depth) / depth : 0.;
            return a * a + b * b + c * c <= 1.;
        };
        for (int z = 0; z < result.size.z; z++)
            for (int x = 0; x < width; x++)
                for (int y = 0; y < height; y++) {
                    if (!inside(x, y, z))
                        continue;
                    bool edge = !inside(x - 1, y, z) || !inside(x + 1, y, z) || !inside(x, y + 1, z) ||
                                (kind == Dome && (!inside(x, y, z - 1) || !inside(x, y, z + 1)));
                    if (edge)
                        put(x, y, z, kind == Vault && (z == 0 || z == depth - 1) ? kit.trim : kit.wall);
                }
    } else if (kind == Straight) {
        result.size.z = height;
        auto step = stair("south");
        for (int y = 0; y < height; y++)
            for (int x = 0; x < width; x++)
                put(x, y, y, step);
    } else if (kind == Spiral) {
        result.size = {3, height, 3};
        const Pos ring[]{{0, 0, 0}, {1, 0, 0}, {2, 0, 0}, {2, 0, 1},
                         {2, 0, 2}, {1, 0, 2}, {0, 0, 2}, {0, 0, 1}};
        const Id steps[]{stair("east"), stair("south"), stair("west"), stair("north")};
        for (int y = 0; y < height; y++) {
            put(1, y, 1, kit.trim);
            auto corner = ring[(2 * y) % 8], riser = ring[(2 * y + 1) % 8];
            put(corner.x, y, corner.z, kit.floor);
            put(riser.x, y, riser.z, steps[y % 4]);
        }
    } else if (kind == Tree) {
        int trunk = std::max(1, height * 2 / 3);
        for (int y = 0; y < trunk; y++)
            put(width / 2, y, depth / 2, kit.trim);
        for (int z = 0; z < depth; z++)
            for (int x = 0; x < width; x++)
                for (int y = height / 3; y < height; y++) {
                    auto a = (2. * x + 1 - width) / width, b = (y - trunk) * 3. / height,
                         c = (2. * z + 1 - depth) / depth;
                    if ((x == width / 2 && z == depth / 2 && y < trunk) ||
                        a * a + b * b + c * c > 1.0 - (noise({x, y, z}, rule.seed) % 30) * .01)
                        continue;
                    put(x, y, z, kit.leaves);
                }
    }
    // Test neighbors on the finished, unweathered model. Applying in a second
    // pass avoids order dependence when the match is the wall or weather block.
    if (kit.amount && kit.weather != kit.wall) {
        QList<Pos> matches;
        for (const auto &[p, id] : result.blocks) {
            if (id != kit.wall || result.tiles.contains(p) || p.y < kit.minY || p.y > kit.maxY)
                continue;
            int exposed = 0;
            bool near = kit.adjacent.isEmpty();
            for (auto dir : dirs) {
                auto neighbor = result.blocks.find(p + dir);
                if (neighbor == result.blocks.end())
                    ++exposed;
                else if (!near && base(nameOf(neighbor->second)) == kit.adjacent)
                    near = true;
            }
            if (!near || exposed < kit.minimumFaces)
                continue;
            int bias = kit.amount;
            if (kit.weighted)
                bias = std::min(100, kit.amount * (height + std::max(0, height - p.y)) *
                                         std::min(4, exposed) / (height * 3));
            if (int(noise(p, rule.seed) % 100) < bias)
                matches.append(p);
        }
        for (auto p : std::as_const(matches))
            result.blocks[p] = kit.weather;
        if (weathered)
            *weathered = matches.size();
    }
    return result;
}

struct Request {
    int mode, index;
    Tag kit;
    bool capture = false, vary = false, autoJoin = true;
    Pos origin{};
    Recipe recipe;
    int count = 1, columns = 1, gap = 2;
};
struct Review {
    Pattern sample;
    QString summary;
    int weathered = 0;
};

// Check the complete assembly, not the isolated bay. A torch, ladder or door
// in the panel can depend on the floor, lintel or adjoining wall.
void checkPanel(const World &w, Box box, const BuildReport &before = {}) {
    auto report = checkBuild(w, box, false, CheckScope::Standalone);
    for (const auto &issue : report.issues) {
        // An existing custom detail can have a support outside its own part.
        if (std::ranges::any_of(before.issues, [&](const BuildIssue &old) {
                return old.pos == issue.pos && old.id == issue.id && old.reason == issue.reason;
            }))
            continue;
        fail(pretty(issue.id) + " at " + coords(issue.pos) + ". " + issue.reason);
    }
    if (report.count > report.issues.size())
        fail("Resolve the existing build issues before revising this panel.");
}

Review run(World &w, const Request &request) {
    auto root = w.extensions.value("Style");
    if (!root.at("Kits").type)
        root["Kits"] = Tag::array();
    auto &kits = root["Kits"].list;
    const auto index = request.index, mode = request.mode;
    if (mode != Capture && (index < 0 || index >= int(kits.size())))
        fail("Save a kit first.");
    auto data = request.kit;
    auto area = w.selection.value_or(Box{});
    if (request.capture)
        capturePanel(data, w, area);
    Review review;
    if (mode == Capture || mode == Revise) {
        auto name = data.text("Name").trimmed();
        if (name.isEmpty() || name.size() > 45)
            fail("Name the kit using up to 45 characters.");
        for (int i = 0; i < int(kits.size()); i++)
            if ((mode == Capture || i != index) && !name.compare(kits[i].text("Name"), Qt::CaseInsensitive))
                fail("A kit with this name already exists.");
        data["Name"] = name;
    }
    const auto name = data.text("Name");
    Kit kit(data);
    auto sample = [&] {
        Pos size{std::max(11, kit.bay.size.x + 4), std::max(6, kit.bay.size.y + 3), 1};
        return generate(kit, {Facade, size, 42}, &review.weathered);
    };
    if (mode == Capture) {
        if (kits.size() >= 128)
            fail("This project already has 128 style kits.");
        data["Designs"] = Tag::array();
        kits.push_back(data);
        review.sample = sample();
        review.summary = kit.bay.empty()
                             ? "Saves the palette with a generated window layout."
                             : "Capture a " + dims(kit.bay.size) +
                                   " panel. Empty cells make openings. The original stays independent.";
    } else if (mode == Build) {
        auto &record = kits.at(index);
        auto &designs = record["Designs"].list;
        int serial = designs.size() + 1;
        int columns = std::min(request.columns, request.count);
        Pos stride{};
        QList<Recipe> recipes;
        qint64 work = 0;
        for (int i = 0; i < request.count; i++) {
            auto r = request.recipe;
            if (request.vary) {
                r.seed += i;
                r.size.x += 2 * (i % 5);
                r.size.z += 2 * ((i / 5) % 5);
                r.size.y += (i / 25);
            }
            work += qint64(r.size.x) * std::max(r.size.z, r.size.y) * (r.size.y + r.size.x / 2);
            if (work > 3000000)
                fail("Use a smaller batch or reduce the footprint.");
            stride = glm::max(stride, r.size);
            recipes.append(r);
        }
        record["Last"] = request.recipe.save({});
        record["Last"]["Vary"] = request.vary;
        record["Last"]["Count"] = request.count;
        record["Last"]["Columns"] = request.columns;
        record["Last"]["Gap"] = request.gap;
        stride.z = std::max(stride.z, stride.y);
        stride += request.gap;
        Box group;
        QSet<QString> names;
        for (const auto &part : std::as_const(w.parts))
            names.insert(part.name.toCaseFolded());
        auto before = w.count;
        for (int i = 0; i < recipes.size(); i++) {
            auto r = recipes.at(i);
            Pos to = request.origin + Pos((i % columns) * stride.x, 0, (i / columns) * stride.z);
            auto model = generate(kit, r, !i ? &review.weathered : nullptr);
            Box box(to, to + model.size - 1);
            w.visit(box, [&](Pos p, Id) {
                fail("Existing block at " + coords(p) + ". Move the batch to an empty area.");
            });
            for (const auto &entity : w.entities.list)
                if (entityInside(entity, box))
                    fail("The footprint contains an existing entity.");
            for (const auto &part : std::as_const(w.parts))
                if (!part.copies.empty())
                    for (int j = -1; j < part.copies.size(); ++j)
                        if (box.intersects(part.occurrence(j)))
                            fail("A generated footprint would enter a linked part.");
            model.stamp(w, to);
            if (r.kind == House || r.kind == Facade)
                checkPanel(w, box);
            QString label;
            do
                label = name + " " + kinds.at(r.kind) + " " + QString::number(serial++);
            while (names.contains(label.toCaseFolded()));
            names.insert(label.toCaseFolded());
            Part part{label, box, {}};
            designs.push_back(r.save(part.uid));
            w.parts.append(part);
            group.add(box.lo);
            group.add(box.hi);
            if (!i)
                review.sample = std::move(model);
        }
        validateParts(w.parts);
        w.selection = group;
        review.summary =
            QString("%1   ·   %2 blocks\n%3 overall. First variation shown.")
                .arg(request.count == 1 ? "1 named part" : QString("%1 named parts").arg(request.count))
                .arg(w.count - before)
                .arg(dims(group.size()));
    } else if (mode == Revise) {
        Kit previous(kits.at(index));
        auto &designs = data["Designs"].list;
        int edited = 0, kept = 0, builds = 0, skipped = 0;
        qint64 work = 0;
        for (const auto &entry : designs) {
            auto r = Recipe::read(entry);
            auto part = std::ranges::find(std::as_const(w.parts), entry.text("Part"), &Part::uid);
            if (part == w.parts.cend() || !part->copies.empty()) {
                ++skipped;
                continue;
            }
            if ((work += part->source.volume()) > 8000000)
                fail("This kit has too many buildings to revise at once.");
            auto orient = [&](Pattern &p) {
                if (part->basis & 4)
                    p.transform(Transform::MirrorX);
                for (int i = 0; i < (part->basis & 3); ++i)
                    p.transform(Transform::Rotate);
            };
            auto old = generate(previous, r);
            orient(old);
            if (old.size != part->source.size()) {
                ++skipped;
                continue;
            }
            auto next = generate(kit, r, review.sample.empty() ? &review.weathered : nullptr);
            orient(next);
            if (next.size != old.size)
                fail("This update would change a building's footprint.");
            ++builds;
            World baseline, proposal;
            old.stamp(baseline, part->source.lo);
            next.stamp(proposal, part->source.lo);
            auto panel = r.kind == House || r.kind == Facade;
            auto before = panel ? checkBuild(w, part->source, false, CheckScope::Standalone) : BuildReport{};
            // Pasted panes, fences and walls are joined in context by the editor.
            // Compare against that same layout when detecting manual edits.
            if (request.autoJoin) {
                for (const auto &[point, id] : old.blocks)
                    if (autoConnects(id))
                        updateConnectionsAt(baseline, part->source.lo + point);
                for (const auto &[point, id] : next.blocks)
                    if (autoConnects(id))
                        updateConnectionsAt(proposal, part->source.lo + point);
            }
            part->source.each([&](Pos p) {
                if (metadata::sameCell(baseline, proposal, p))
                    return;
                // Include empty cells in the comparison to preserve openings
                // and added blocks, even when the new panel covers more space.
                if (!metadata::sameCell(w, baseline, p)) {
                    ++kept;
                    return;
                }
                auto id = proposal.get(p);
                if (!proposal.tile(p) && w.tile(p))
                    w.put(p, 0);
                w.put(p, id, proposal.tile(p));
                ++edited;
            });
            if (panel)
                checkPanel(w, part->source, before);
            if (review.sample.empty())
                review.sample = std::move(next);
        }
        kits[index] = data;
        if (review.sample.empty())
            review.sample = sample();
        review.summary = QString("%1 block changes in %2 designs. %3 manual edits protected. %4 missing, "
                                 "resized or linked designs skipped.")
                             .arg(edited)
                             .arg(builds)
                             .arg(kept)
                             .arg(skipped);
    } else {
        auto i = sourcePart(w, area);
        if (i < 0)
            fail("Select a generated part using the Parts panel.");
        auto &designs = kits[index]["Designs"].list;
        if (!std::erase_if(designs, [&](const Tag &r) { return r.text("Part") == w.parts.at(i).uid; }))
            fail("This part is independent of the chosen kit.");
        review.summary = "Keep all blocks in " + w.parts.at(i).name + " and stop applying shared updates.";
    }
    w.extensions["Style"] = std::move(root);
    return review;
}

} // namespace
Pattern roofOption(Pos size, Id stairs, Id trim, bool hip) {
    Tag data;
    for (int i = 0; i < roles.size(); i++)
        data[roles[i]] = defaults[i];
    data["Stairs"] = nameOf(stairs);
    data["Trim"] = nameOf(trim);
    return generate(Kit(data), {hip ? Hip : Gable, size, 0});
}
QPixmap stylePreview(Assets &assets, const Pattern &p) {
    QPixmap output(270, 218);
    output.fill(QColor("#1b1e24"));
    if (p.blocks.empty())
        return output;
    QPainter painter(&output);
    auto s = p.size;
    double step = std::min(250. / (s.x + s.z + 1), 195. / (s.y + .46 * (s.x + s.z) + 1));
    std::multimap<int, Pos> order;
    for (const auto &[point, id] : p.blocks)
        if (!p.blocks.contains(point + Pos(1, 0, 0)) || !p.blocks.contains(point + Pos(0, 0, -1)) ||
            !p.blocks.contains(point + Pos(0, 1, 0)))
            order.emplace(point.x + point.y - point.z, point);
    auto side = std::max(2, int(std::ceil(step * 2.15)));
    QHash<Id, QPixmap> icons;
    for (auto [key, point] : order) {
        auto id = p.blocks.at(point);
        if (!icons.contains(id))
            icons[id] = assets.icon(id).scaled(side, side, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
        auto horizontal = point.x + point.z - (s.x + s.z - 2) * .5;
        auto vertical = (point.x - point.z - (s.x - s.z) * .5) * .46 - point.y + (s.y - 1) * .5;
        painter.drawPixmap(QPointF(135 + step * horizontal - side * .5, 109 + step * vertical - side * .5),
                           icons[id]);
    }
    return output;
}
void showStyle(Editor &editor) {
    auto &w = editor.w;
    auto library = w.extensions.value("Style");
    const auto &kits = library.at("Kits").list;
    QDialog d(&editor);
    d.setObjectName("styleDialog");
    d.setWindowTitle("Style library");
    auto layout = new QVBoxLayout(&d);
    auto top = new QHBoxLayout;
    layout->addLayout(top);
    auto choice = [&](QString name, QStringList values) {
        auto box = new QComboBox;
        box->setObjectName(name);
        box->addItems(values);
        return box;
    };
    auto action = choice("styleAction",
                         {"Save new kit", "Build variations", "Revise shared kit", "Detach selected part"});
    auto kit = choice("styleKit", {});
    for (const auto &data : kits)
        kit->addItem(data.text("Name"));
    top->addWidget(action);
    top->addWidget(kit, 1);
    auto body = new QHBoxLayout;
    layout->addLayout(body, 1);
    auto pages = new QStackedWidget;
    body->addWidget(pages, 1);
    auto page = [&] {
        auto widget = new QWidget;
        auto form = new QFormLayout(widget);
        pages->addWidget(widget);
        return form;
    };
    auto spin = [](QString name, int lo, int hi, int value, QString prefix = {}) {
        auto n = new QSpinBox;
        n->setObjectName(name);
        n->setRange(lo, hi);
        n->setValue(value);
        n->setPrefix(prefix);
        n->setKeyboardTracking(false);
        return n;
    };
    auto materials = page();
    auto name = new QLineEdit;
    name->setObjectName("styleName");
    materials->addRow("Name", name);
    auto usePanel = new QCheckBox("Capture selection as a repeating wall panel");
    usePanel->setObjectName("captureBay");
    materials->addRow(usePanel);
    QList<QLineEdit *> fields;
    for (const auto &role : roles) {
        auto field = new QLineEdit;
        field->setObjectName(role);
        auto complete = new QCompleter(blockRegistry().keys(), field);
        complete->setFilterMode(Qt::MatchContains);
        field->setCompleter(complete);
        fields.append(field);
        materials->addRow(role, field);
    }
    auto amount = spin("styleAmount", 0, 100, 12);
    amount->setSuffix("%");
    auto weighted = new QCheckBox("Favor low, exposed walls");
    weighted->setObjectName("styleWeighted");
    auto rates = new QHBoxLayout;
    rates->addWidget(amount);
    rates->addWidget(weighted);
    materials->addRow("Weathering", rates);
    auto minY = spin("styleMinY", 0, 127, 0);
    auto maxY = spin("styleMaxY", 0, 127, 127);
    auto heightRange = new QHBoxLayout;
    heightRange->addWidget(minY);
    heightRange->addWidget(new QLabel("to"));
    heightRange->addWidget(maxY);
    materials->addRow("Local Y", heightRange);
    auto faces = spin("styleMinFaces", 0, 6, 0);
    faces->setSpecialValueText("Any");
    materials->addRow("Min open faces", faces);
    auto adjacent = new QLineEdit;
    adjacent->setObjectName("styleAdjacent");
    adjacent->setClearButtonEnabled(true);
    adjacent->setPlaceholderText("Any material");
    auto complete = new QCompleter(blockRegistry().keys(), adjacent);
    complete->setFilterMode(Qt::MatchContains);
    adjacent->setCompleter(complete);
    materials->addRow("Next to", adjacent);
    auto shape = page();
    auto generator = choice("generator", kinds);
    shape->addRow("Generator", generator);
    Pos origin = w.selection ? w.selection->lo : Pos(glm::floor(editor.v->target));
    Pos size = w.selection ? w.selection->size() : Pos(9, 5, 9);
    auto location = new QHBoxLayout;
    auto extent = new QHBoxLayout;
    QList<QSpinBox *> xyz, whd;
    for (int i = 0; i < 3; i++) {
        auto axis = QString("XYZ").mid(i, 1);
        auto a = spin("style" + axis, -30000000, 30000000, origin[i], axis + " ");
        auto b = spin("styleSize" + axis, 3, i == 1 ? 60 : 88, size[i] < 3 ? (i == 1 ? 5 : 9) : size[i],
                      axis + " ");
        xyz.append(a);
        whd.append(b);
        location->addWidget(a);
        extent->addWidget(b);
    }
    shape->addRow("Origin", location);
    shape->addRow("Dimensions", extent);
    auto count = spin("styleCount", 1, 100, 1);
    auto columns = spin("styleColumns", 1, 100, 5);
    auto gap = spin("styleGap", 0, 512, 3);
    auto seed = spin("styleSeed", 0, 1000000000, 42);
    auto vary = new QCheckBox("Vary footprint and roof across the batch");
    vary->setObjectName("styleVary");
    vary->setChecked(true);
    shape->addRow("Quantity", count);
    shape->addRow("Columns", columns);
    shape->addRow("Gap", gap);
    shape->addRow("Seed", seed);
    shape->addRow(vary);
    auto side = new QVBoxLayout;
    body->addLayout(side);
    auto image = new QLabel;
    image->setFixedSize(270, 218);
    auto label = [&](int width) {
        auto l = new QLabel;
        l->setTextFormat(Qt::PlainText);
        l->setWordWrap(true);
        l->setFixedWidth(width);
        l->setObjectName("muted");
        return l;
    };
    auto status = label(270);
    auto countLabel = label(270);
    countLabel->setObjectName("styleWeatherPreview");
    auto help = label(270);
    side->addWidget(image);
    side->addWidget(countLabel);
    side->addWidget(status);
    side->addWidget(help);
    side->addStretch();
    auto row = new QHBoxLayout;
    layout->addLayout(row);
    row->addStretch();
    auto cancel = new QPushButton("Cancel");
    auto apply = new QPushButton("Apply");
    apply->setObjectName("export");
    row->addWidget(cancel);
    row->addWidget(apply);
    auto reset = [&] {
        int mode = action->currentIndex();
        pages->setCurrentIndex(mode == Build ? 1 : 0);
        pages->setEnabled(mode != Detach);
        kit->setEnabled(mode != Capture);
        bool selected = mode != Capture && kit->currentIndex() >= 0;
        auto saved = selected ? kits.at(kit->currentIndex()) : Tag{};
        name->setText(selected ? saved.text("Name") : "Village " + QString::number(kits.size() + 1));
        for (int i = 0; i < fields.size(); i++)
            fields[i]->setText(selected ? saved.text(roles[i]) : defaults[i]);
        amount->setValue(saved.value("Amount", 12));
        minY->setValue(saved.value("MinY"));
        maxY->setValue(saved.value("MaxY", 127));
        faces->setValue(saved.value("MinFaces"));
        weighted->setChecked(saved.value("Weighted", 1));
        adjacent->setText(saved.text("Adjacent"));
        usePanel->setChecked(mode == Capture && w.selection && std::min(size.x, size.z) == 1);
        auto &last = saved.at("Last");
        if (last.type) {
            seed->setValue(last.value("Seed"));
            count->setValue(last.value("Count"));
            gap->setValue(last.value("Gap"));
            columns->setValue(last.value("Columns"));
            vary->setChecked(last.value("Vary"));
            generator->setCurrentIndex(std::clamp(last.value("Shape"), 0, int(kinds.size() - 1)));
            if (!w.selection)
                for (int i = 0; i < 3; i++)
                    whd[i]->setValue(last.at("Size").value(QString("XYZ").mid(i, 1)));
        }
        apply->setText(action->currentText());
    };
    auto request = [&] {
        Request r{};
        r.autoJoin = editor.v->connectBlocks;
        r.mode = action->currentIndex();
        r.index = kit->currentIndex();
        if (r.index >= 0 && r.mode != Capture)
            r.kit = kits.at(r.index);
        if (r.mode == Capture || r.mode == Revise) {
            r.kit["Name"] = name->text().trimmed();
            for (int i = 0; i < fields.size(); i++)
                r.kit[roles[i]] = fields[i]->text().trimmed();
            r.kit["Amount"] = amount->value();
            r.kit["MinY"] = minY->value();
            r.kit["MaxY"] = maxY->value();
            r.kit["MinFaces"] = faces->value();
            r.kit["Weighted"] = weighted->isChecked();
            r.kit["Adjacent"] = adjacent->text().trimmed();
            r.capture = usePanel->isChecked();
        }
        for (int i = 0; i < 3; i++) {
            r.origin[i] = xyz[i]->value();
            r.recipe.size[i] = whd[i]->value();
        }
        r.recipe.kind = generator->currentIndex();
        r.recipe.seed = seed->value();
        r.count = count->value();
        r.columns = columns->value();
        r.gap = gap->value();
        r.vary = vary->isChecked();
        return r;
    };
    auto preview = [&] {
        auto r = request();
        countLabel->clear();
        help->setText(r.mode == Build
                          ? "Origin is the minimum corner. Houses add a roof above wall height. Arches and "
                            "façades use one layer. Spiral stairs use a 3 × 3 footprint. Straight stairs run "
                            "south one block per rise."
                          : "Capture a one-block-deep panel facing north. Weathering affects wall blocks. "
                            "Y starts at 0 at the base. Open faces touch air. Next to matches a shared face "
                            "inside the generated model.");
        try {
            auto copy = metadata::snapshot(w);
            copy.selection = w.selection;
            auto result = run(copy, r);
            image->setPixmap(stylePreview(editor.assets, result.sample));
            if (!result.sample.empty())
                countLabel->setText(QString("Weathered wall blocks in preview   %1").arg(result.weathered));
            status->setText(result.summary);
            return true;
        } catch (const std::exception &ex) {
            image->clear();
            status->setText(ex.what());
            return false;
        }
    };
    QTimer timer;
    timer.setSingleShot(true);
    auto dirty = [&] { timer.start(160); };
    QObject::connect(&timer, &QTimer::timeout, &d, preview);
    for (auto field : d.findChildren<QSpinBox *>())
        QObject::connect(field, &QSpinBox::valueChanged, &d, dirty);
    for (auto field : d.findChildren<QLineEdit *>())
        QObject::connect(field, &QLineEdit::textChanged, &d, dirty);
    for (auto field : {usePanel, vary, weighted})
        QObject::connect(field, &QCheckBox::toggled, &d, dirty);
    for (auto field : {action, kit})
        QObject::connect(field, &QComboBox::currentIndexChanged, &d, [&] {
            reset();
            dirty();
        });
    QObject::connect(generator, &QComboBox::currentIndexChanged, &d, dirty);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(apply, &QPushButton::clicked, &d, [&] {
        timer.stop();
        if (!preview())
            return;
        auto edit = request();
        auto rev = w.revision;
        editor.apply(action->currentText(), [&] { run(w, edit); });
        if (w.revision != rev)
            d.accept();
    });
    if (!kits.empty())
        action->setCurrentIndex(Build);
    reset();
    timer.stop();
    preview();
    d.exec();
}
