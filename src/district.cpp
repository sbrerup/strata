#include "district.h"
#include "alternatives.h"
#include "editor.h"
#include "metadata.h"
#include "modeling.h"
#include "site.h"
#include "placement.h"
#include "assist.h"

namespace {
using generated::Cell;
using generated::EditCell;
constexpr auto districtKey = "Waterfront";
constexpr int pitch = 11, terrace = 24;
const QStringList roofs{"spruce", "brick", "dark_prismarine", "deepslate_tile", "cherry"};
struct Plot {
    bool build = true;
    int floors = 0, zone = 0, setback = 0, limit = 0;
};
struct District {
    Pos origin{};
    int columns = 10, rows = 4, half = 2, raise = 0, rise = 1, setback = 2, floors = 2, limit = 4, roof = 0;
    int route = 0, planting = 0, depth = 8;
    bool gate = true;
    QList<Box> landmarks;
    QMap<int, Plot> plots;
    int grade(int row) const { return raise + row * rise; }
    int road(int row) const { return row ? 2 : half; }
    int offset(int row, int column) const {
        int front = plots.value(row * 16 + column).setback;
        return front ? front : setback;
    }
    Pos entrance(int row, int column) const {
        return origin +
               Pos(column * pitch + 5, grade(row) + 1, row * terrace + road(row) + offset(row, column) + 1);
    }
    Box gatehouse() const { return {origin + Pos(-15, -4, -4), origin + Pos(-9, 10, 4)}; }
    int east() const { return columns * pitch + 1; }
    int south() const { return (rows - 1) * terrace + 18; }
};

Tag encodeDistrict(const District &s, const Map<EditCell> &owned) {
    Tag t;
    t["Version"] = 1;
    t["Anchor"] = metadata::point(s.origin);
    t["Columns"] = s.columns;
    t["Rows"] = s.rows;
    t["Half"] = s.half;
    t["Raise"] = s.raise;
    t["Rise"] = s.rise;
    t["Setback"] = s.setback;
    t["Floors"] = s.floors;
    t["Limit"] = s.limit;
    t["Roof"] = s.roof;
    t["Route"] = s.route;
    t["Planting"] = s.planting;
    t["Depth"] = s.depth;
    t["Gate"] = s.gate;
    auto &landmarks = t["Landmarks"] = Tag::array();
    for (auto b : s.landmarks)
        landmarks.list.push_back(metadata::box(b));
    auto &plots = t["Plots"] = Tag::array();
    for (auto [k, v] : s.plots.asKeyValueRange()) {
        Tag lot;
        lot["Index"] = k;
        lot["Build"] = v.build;
        lot["Floors"] = v.floors;
        lot["Use"] = v.zone;
        lot["Setback"] = v.setback;
        lot["Limit"] = v.limit;
        plots.list.push_back(lot);
    }
    generated::store(t, owned);
    return t;
}
District decodeDistrict(const Tag &t) {
    District s;
    auto value = [&](QString k, int lo, int hi) {
        auto v = t.value(k, -999);
        if (v < lo || v > hi)
            fail("Invalid waterfront settings.");
        return v;
    };
    value("Version", 1, 1);
    s.origin = metadata::point(t.at("Anchor"));
    s.columns = value("Columns", 1, 12);
    s.rows = value("Rows", 1, 5);
    s.half = value("Half", 1, 5);
    s.raise = value("Raise", -4, 8);
    s.rise = value("Rise", 0, 4);
    s.setback = value("Setback", 1, 4);
    s.floors = value("Floors", 1, 4);
    s.limit = value("Limit", 1, 4);
    s.roof = value("Roof", 0, 4);
    s.route = value("Route", 0, 2);
    s.planting = value("Planting", 0, 2);
    s.depth = value("Depth", 1, 16);
    s.gate = value("Gate", 0, 1);
    if (t.at("Landmarks").list.size() > 128 || t.at("Plots").list.size() > 60)
        fail("Invalid waterfront record.");
    for (const auto &item : t.at("Landmarks").list)
        s.landmarks.append(metadata::box(item));
    for (const auto &lot : t.at("Plots").list) {
        auto level = lot.value("Floors"), zone = lot.value("Use"), offset = lot.value("Setback"),
             limit = lot.value("Limit");
        if (level < 0 || level > 4 || zone < 0 || zone > 2 || offset < 0 || offset > 4 || limit < 0 ||
            limit > 4)
            fail("Invalid plot level.");
        s.plots[lot.value("Index")] = {bool(lot.value("Build")), level, zone, offset, limit};
    }
    return s;
}

struct Impact {
    QString name;
    Pos at;
    Box base;
    int foundation = 0, obstructed = 0;
    bool crossing = false;
    int setback = 0, floors = 0;
    WalkRoute access{};
};
enum Layer { Earth, Street, Wall, Roof, Water, Landmark, Clash };
constexpr QRgb inks[] = {0xff719172, 0xffa4adb1, 0xffd0b38b, 0xffbc815c, 0xff4987ac, 0xffb49adc, 0xffe5695e};
struct Preview {
    Map<Cell> writes;
    Map<EditCell> owned;
    QList<Impact> impacts;
    int houses = 0, crossings = 0, warning = 0, locked = 0, excavation = 0, fill = 0, conflicts = 0;
    int failedRoutes = 0;
    Box extent;
    QImage map;
    Pos first{};
};

// The anchor is the west end of the main street. +X follows the quay, +Z climbs inland.
Preview planDistrict(const District &s, const World &w, const Survey *site, const Map<EditCell> &previous,
                     bool existing, WalkOptions options) {
    Preview plan;
    plan.map = QImage(s.east() + 18, s.south() + 12, QImage::Format_RGB32);
    plan.map.fill(0xff202932);
    auto color = [&](Pos p, Layer layer) {
        QPoint q(p.x - s.origin.x + 16, p.z - s.origin.z + 10);
        if (plan.map.valid(q))
            plan.map.setPixel(q, inks[layer]);
    };
    auto current = [&](Pos p) { return Cell{w.get(p), w.intent.clears(p)}; };
    auto effective = [&](Pos p, Cell c) {
        return c.block || c.clear || !site ? c.block : site->terrain.get(p);
    };
    auto protectedAt = [&](Pos p) {
        return (existing && s.gate && s.gatehouse().has(p)) || isProtected(site, p) || w.tile(p) ||
               (site && site->terrain.tile(p)) ||
               std::ranges::any_of(s.landmarks, [&](Box b) { return b.has(p); });
    };
    Set locked;
    for (const auto &[p, cell] : previous) {
        if (protectedAt(p) || current(p) != cell.after) {
            plan.owned[p] = cell;
            locked.insert(p);
        } else
            plan.writes[p] = cell.baseline(site ? site->terrain.get(p) : Id(0));
    }
    auto original = [&](Pos p) {
        auto it = plan.writes.find(p);
        return it == plan.writes.end() ? current(p) : it->second;
    };
    Map<Id> goals;
    Set grading;
    auto put = [&](Pos p, Id id, Layer layer) {
        if (!legal(p))
            fail("Move this waterfront inside the project limits.");
        goals[p] = id;
        if (id) {
            color(p, layer);
            plan.extent.add(p);
        }
    };
    auto at = [&](int x, int y, int z) { return s.origin + Pos(x, y, z); };
    const Id stone = block("stone"), masonry = block("stone_bricks"), deepslate = block("polished_deepslate"),
             road = block("andesite"), water = block("water"), sand = block("sandstone"),
             grass = block("grass_block"), soil = block("dirt"), paving = block("smooth_stone"),
             glass = block("glass"), log = block("spruce_log");
    auto ground = [&](Pos p, Id id, Layer layer, bool pier = false) {
        put(p, id, layer);
        grading.insert(p);
        for (int i = 1; i <= s.depth; ++i) {
            Pos below = p + i * dirs[3];
            if (effective(below, original(below)))
                break;
            put(below, pier ? masonry : i > 2 ? stone : s.planting == 1 ? sand : soil, layer);
            grading.insert(below);
        }
        // Remove existing obstacles only within the reviewed headroom.
        for (int i = 1; i <= 3; ++i) {
            Pos above = p + i * dirs[2];
            if (effective(above, original(above)))
                put(above, 0, Earth);
        }
    };
    // Two service lanes meet each block of five plots. Keep the final connector
    // even when a row ends with fewer than five houses.
    QList<int> streets;
    for (int col = 0; col < s.columns; col += 5)
        streets.append(col * pitch);
    streets.append(s.columns * pitch);
    for (int row = 0; row < s.rows; ++row)
        for (auto x : streets) {
            auto p = at(x, s.grade(row), row * terrace);
            plan.impacts.append({"Crossing " + QString::number(++plan.crossings),
                                 p,
                                 {p + Pos(-1, 0, -s.road(row)), p + Pos(1, 0, s.road(row))},
                                 0,
                                 0,
                                 true});
        }
    for (int z = -s.half - 3; z <= s.south(); ++z) {
        int row = std::clamp((z + 2) / terrace, 0, s.rows - 1);
        int dz = z - row * terrace;
        int y = s.grade(row);
        if (dz > 17 && row + 1 < s.rows)
            y += std::min(s.rise, dz - 17);
        for (int x = -1; x <= s.east(); ++x) {
            bool cross = std::ranges::any_of(streets, [&](int cx) { return std::abs(x - cx) <= 1; });
            bool lane = std::abs(dz) <= s.road(row);
            bool waterfront = z < -s.half;
            bool paved = lane || cross || waterfront;
            auto p = at(x, y, z);
            Id material = paved ? (waterfront ? masonry : road) : (s.planting == 1 ? sand : grass);
            if (!row && !dz && s.route == 2 && !cross) {
                ground(p + dirs[3], masonry, Water, true);
                put(p, water, Water);
            } else {
                ground(p, material, paved ? Street : Earth, waterfront);
                if (!row && !dz && s.route == 1)
                    put(p + dirs[2], block("rail[shape=east_west]"), Street);
            }
        }
    }
    // A continuous stone apron and a shallow, lined water edge.
    for (int x = -1; x <= s.east(); ++x)
        for (int z = -s.half - 5; z <= -s.half - 4; ++z) {
            auto p = at(x, s.raise - 2, z);
            ground(p, masonry, Water, true);
            if (z == -s.half - 4 && x >= 0 && x < s.east())
                put(p + dirs[2], water, Water);
            else
                put(p + dirs[2], masonry, Street);
        }
    auto stair = [&](QString facing) { return block(roofs[s.roof] + "_stairs[facing=" + facing + "]"); };
    const auto left = stair("east"), right = stair("west");
    const auto ridge = block(roofs[s.roof] + "_slab");
    const Id walls[] = {block("smooth_sandstone"), block("calcite"), block("packed_mud"),
                        block("white_terracotta")};
    const auto lower = block("spruce_door[facing=north,half=lower]"),
               upper = block("spruce_door[facing=north,half=upper]");
    for (int row = 0; row < s.rows; ++row)
        for (int col = 0; col < s.columns; ++col) {
            auto lot = s.plots.value(row * 16 + col);
            auto door = s.entrance(row, col);
            const int levels = lot.floors ? lot.floors : s.floors;
            Pos base = door + dirs[3];
            auto label = QString("%1%2").arg(QChar('A' + row)).arg(col + 1);
            const int limit = lot.limit ? std::min(s.limit, lot.limit) : s.limit;
            if (lot.build && levels > limit)
                fail(QString("Plot %1 exceeds the %2-floor limit.").arg(label).arg(limit));
            if (!lot.build) {
                // A vacant plot keeps a planted courtyard and the same grading.
                auto tree = base + Pos(0, 0, 3);
                auto stem = s.planting == 1   ? block("jungle_log")
                            : s.planting == 2 ? block("spruce_log")
                                              : block("oak_log");
                auto leaves = placementDefault(block(s.planting == 1   ? "jungle_leaves"
                                                     : s.planting == 2 ? "spruce_leaves"
                                                                       : "oak_leaves"));
                for (int y = 1; y <= 4; ++y)
                    put(tree + y * dirs[2], stem, Earth);
                for (int x = -2; x <= 2; ++x)
                    for (int z = -2; z <= 2; ++z)
                        for (int y = 3; y <= 5; ++y)
                            if (std::abs(x) + std::abs(z) + y <= 7 && (x || z || y == 5))
                                put(tree + Pos(x, y, z), leaves, Earth);
                plan.impacts.append({label + " · Court", tree, {}});
                continue;
            }
            ++plan.houses;
            int front = s.offset(row, col);
            if (lot.zone)
                label += lot.zone == 1 ? " · Shop" : " · Works";
            plan.impacts.append({label,
                                 door,
                                 {base + Pos(-3, -s.depth, 0), base + Pos(3, 0, 6)},
                                 0,
                                 0,
                                 false,
                                 front,
                                 levels});
            int top = levels * 4;
            Id facade = lot.zone == 2 ? block("bricks") : walls[(row + col) % 4];
            for (int walk = 1; walk <= front; ++walk)
                put(base - Pos(0, 0, walk), paving, Street);
            if (lot.zone == 1)
                for (int x = -2; x <= 2; ++x)
                    put(base + Pos(x, 3, -1), block(x % 2 ? "white_wool" : "red_wool"), Wall);
            for (int x = -3; x <= 3; ++x)
                for (int z = 0; z <= 6; ++z) {
                    auto floor = base + Pos(x, 0, z);
                    put(floor, masonry, Wall);
                    for (int i = 1; i <= s.depth; ++i) {
                        auto p = floor + i * dirs[3];
                        if (!grading.contains(p))
                            break;
                        put(p, masonry, Wall);
                    }
                    int peak = top + 3 - std::abs(x);
                    for (int h = 1; h <= peak; ++h) {
                        const bool end = z == 0 || z == 6;
                        bool side = std::abs(x) == 3;
                        Id id = 0;
                        if (h % 4 == 0 && h <= top)
                            id = block("spruce_planks");
                        else if (end && side)
                            id = log;
                        else if (end || side) {
                            bool window = (end ? std::abs(x) == 2 : z == 2 || z == 4) &&
                                          (h % 4 == 2 || h % 4 == 3) && h <= top;
                            id = window ? glass : facade;
                        }
                        if (!z && !x && h <= 2)
                            id = h == 1 ? lower : upper;
                        if (lot.zone == 1 && !z && x && std::abs(x) < 3 && h <= 2)
                            id = glass;
                        // Passable internal stairwell with a backed ladder.
                        if (x == -2 && z == 3 && h <= top)
                            id = block("ladder[facing=east]");
                        put(floor + dirs[2] * h, id, Wall);
                    }
                    put(floor + dirs[2] * (peak + 1), x < 0 ? left : x > 0 ? right : ridge, Roof);
                }
        }
    if (s.gate) {
        // The landmark has a fixed threshold. A short ramp takes up the quay change.
        for (int x = -8; x < 0; ++x)
            for (int z = -1; z <= 1; ++z) {
                int y = qRound(double((x + 9) * s.raise) / 9.);
                ground(at(x, y, z), masonry, Street, true);
            }
        if (!existing) {
            for (int x = -15; x <= -9; ++x)
                for (int z = -4; z <= 4; ++z) {
                    put(at(x, 0, z), masonry, Landmark);
                    for (int h = 1; h <= 8; ++h) {
                        bool tower = std::abs(z) >= 2;
                        Id id = h == 8 ? (x % 2 || z % 2 ? deepslate : 0) : h >= 5 || tower ? masonry : 0;
                        if (h == 3 && tower && std::abs(z) == 3)
                            id = glass;
                        put(at(x, h, z), id, Landmark);
                    }
                }
        }
        plan.extent.add(s.gatehouse().lo);
        plan.extent.add(s.gatehouse().hi);
    }
    // Build the proposed delta against the site before the last district edit.
    // Revisions can then put back a prior surface without overwriting later hand edits.
    for (const auto &[p, id] : goals) {
        if (locked.contains(p) || protectedAt(p)) {
            locked.insert(p);
            continue;
        }
        auto before = original(p);
        if (effective(p, before) == id)
            continue;
        Cell after{id,
                   id ? before.clear && current(p).clear : before.clear || (site && site->terrain.get(p))};
        plan.owned[p] = {before, after};
        if (current(p) == after)
            plan.writes.erase(p);
        else
            plan.writes[p] = after;
    }
    if (plan.owned.size() > 500000)
        fail("Reduce district size or fill depth to stay below 500,000 managed cells.");
    for (const auto &[p, id] : plan.writes) {
        auto old = siteBlock(w, site, p), next = effective(p, id);
        if (old && !next)
            ++plan.excavation;
        if (!old && next && grading.contains(p))
            ++plan.fill;
        if (old && !previous.contains(p) && old != next) {
            if (!plan.conflicts++)
                plan.first = p;
            color(p, Clash);
        }
    }
    plan.locked = int(locked.size());
    for (auto p : locked)
        color(p, Landmark);
    auto result = [&](Pos p) {
        auto it = plan.writes.find(p);
        return it == plan.writes.end() ? siteBlock(w, site, p) : effective(p, it->second);
    };
    auto clearance = [&](Impact &impact, Pos floor) {
        std::optional<Pos> obstacle;
        if (!supportsFace(result(floor), dirs[2]))
            obstacle = floor;
        for (int i = 1; !obstacle && i <= 2; ++i) {
            auto id = result(floor + i * dirs[2]);
            if (id && !(i == 1 && id == block("rail[shape=east_west]")))
                obstacle = floor + i * dirs[2];
        }
        if (obstacle) {
            color(floor, Clash);
            if (!impact.access.obstacle)
                impact.access.obstacle = *obstacle;
            ++impact.obstructed;
            ++plan.warning;
        }
    };
    for (auto &impact : plan.impacts) {
        if (!impact.base.valid())
            continue;
        impact.base.each([&](Pos p) {
            if (plan.writes.contains(p))
                ++impact.foundation;
            if (impact.crossing)
                clearance(impact, p);
        });
        if (impact.crossing) {
            // Trace the center lane as well as checking all three lanes for clearance.
            auto first = impact.base.lo + Pos(1, 1, 0), last = impact.base.hi + Pos(-1, 1, 0);
            auto route = traceRoute(result, impact.base, first, last, options);
            if (impact.access.obstacle && !route.obstacle)
                route.obstacle = impact.access.obstacle;
            impact.access = std::move(route);
            continue;
        }
        // Keep the outside approach separate from the route through the doorway.
        // Include the street edge and test the top occupied landing inside the plot.
        for (int i = impact.setback + 1; i >= 1; --i)
            clearance(impact, impact.at - Pos(0, 1, i));
        auto street = impact.at - Pos(0, 0, impact.setback + 1);
        auto landing = impact.at + Pos(-1, 4 * (impact.floors - 1), 3);
        Box room(street + Pos(-3, -1, 0), landing + Pos(4, 1, 3));
        impact.access = traceRoute(result, room, street, landing, options);
        if (impact.access.length < 0) {
            ++plan.failedRoutes;
            if (impact.access.obstacle)
                color(*impact.access.obstacle, Clash);
        }
    }
    return plan;
}

struct MapPreview : QWidget {
    Preview &preview;
    Pos anchor{};
    int selected = -1;
    MapPreview(Preview &p) : preview(p) { setMinimumHeight(145); }
    void paintEvent(QPaintEvent *) override {
        QPainter paint(this);
        paint.fillRect(rect(), QColor("#202932"));
        auto &map = preview.map;
        if (map.isNull())
            return;
        auto fit = map.size().scaled(size(), Qt::KeepAspectRatio);
        QRect target(QPoint((width() - fit.width()) / 2, (height() - fit.height()) / 2), fit);
        paint.drawImage(target, map);
        paint.setPen(Qt::white);
        paint.drawText(10, 18, "↑ N");
        if (selected >= 0 && selected < preview.impacts.size()) {
            auto project = [&](Pos cell) {
                auto offset = cell - anchor + Pos(16, 0, 10);
                return target.topLeft() + QPointF((offset.x + .5) * fit.width() / map.width(),
                                                  (offset.z + .5) * fit.height() / map.height());
            };
            auto &impact = preview.impacts[selected];
            paint.drawEllipse(project(impact.at), 6, 6);
            QPolygonF path;
            for (auto cell : impact.access.path)
                path << project(cell);
            paint.setPen(QPen(QColor("#155f53"), 4));
            paint.drawPolyline(path);
            paint.setPen(QPen(QColor("#8affdc"), 2));
            paint.drawPolyline(path);
            if (impact.access.obstacle) {
                paint.setPen(QPen(QColor("#fff6e8"), 1));
                paint.setBrush(QColor("#e24c42"));
                paint.drawEllipse(project(*impact.access.obstacle), 4, 4);
            }
        }
    }
};
} // namespace

QJsonObject districtContext(const World &w) {
    if (!w.extensions.contains(districtKey))
        return {};
    auto s = decodeDistrict(w.extensions.value(districtKey));
    QJsonArray routes;
    for (int row = 0; row < s.rows; ++row)
        for (int col = 0; col < s.columns; ++col) {
            auto lot = s.plots.value(row * 16 + col);
            if (!lot.build)
                continue;
            auto door = s.entrance(row, col);
            int levels = lot.floors ? lot.floors : s.floors;
            auto street = door - Pos(0, 0, s.offset(row, col) + 1);
            auto landing = door + Pos(-1, 4 * (levels - 1), 3);
            Box room(street + Pos(-3, -1, 0), landing + Pos(4, 1, 3));
            routes.append(QJsonObject{{"name", QString("%1%2").arg(QChar('A' + row)).arg(col + 1)},
                                       {"start", assist::point(street)}, {"finish", assist::point(landing)},
                                       {"area", assist::bounds(room)}});
        }
    return {{"routes", routes}, {"district", QJsonObject{{"raise", s.raise}, {"street", 2*s.half+1},
                                                          {"floors", s.floors}, {"roof", roofs[s.roof]}}}};
}

QJsonObject reviseDistrict(World &w, const QJsonObject &settings) {
    const auto data = w.extensions.value(districtKey);
    if (!w.extensions.contains(districtKey))
        fail("Open an existing Waterfront district to revise it.");
    auto s = decodeDistrict(data);
    s.raise = settings.value("raise").toInt(s.raise);
    s.floors = settings.value("floors").toInt(s.floors);
    s.half = settings.value("street").toInt(2*s.half+1)/2;
    s.roof = roofs.indexOf(settings.value("roof").toString(roofs[s.roof]));
    if (s.roof < 0 || s.raise < -4 || s.raise > 8 || s.half < 1 || s.half > 5 || s.floors < 1 || s.floors > 4)
        fail("Invalid waterfront settings.");
    auto proposal = planDistrict(s, w, siteContext(w).get(), generated::restore(data), true, {});
    if (proposal.warning || proposal.failedRoutes)
        fail("This proposal blocks access. Review the affected entrances in Build → Waterfront district.");
    generated::write(w, proposal.writes);
    w.extensions[districtKey] = encodeDistrict(s, proposal.owned);
    w.selection = proposal.extent;
    return {{"entrances",proposal.houses},{"crossings",proposal.crossings},{"conflicts",proposal.conflicts},
            {"excavation",proposal.excavation},{"preserved",proposal.locked}};
}

void showDistrict(Editor &e) {
    auto site = siteContext(e.w);
    auto data = e.w.extensions.constFind(districtKey);
    const bool existing = data != e.w.extensions.cend();
    District s;
    Map<EditCell> prior;
    if (existing) {
        try {
            s = decodeDistrict(*data);
            prior = generated::restore(*data);
        } catch (const std::exception &ex) {
            e.notify(ex.what());
            return;
        }
    } else {
        s.origin = e.w.selection ? e.w.selection->lo : e.v->planeOrigin;
    }
    const District initial = s;
    Preview proposal;
    QDialog d(&e);
    d.setObjectName("districtDialog");
    d.setWindowTitle("Waterfront district");
    d.resize(QSize(950, 700).boundedTo(e.size() - QSize(32, 60)));
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(10);
    auto top = new QHBoxLayout;
    layout->addLayout(top);
    auto spin = [](QString name, int value, int low, int high, QString prefix = QString()) {
        auto n = new QSpinBox;
        n->setObjectName("district" + name);
        n->setRange(low, high);
        n->setValue(value);
        n->setKeyboardTracking(false);
        if (!prefix.isEmpty())
            n->setPrefix(prefix + "  ");
        return n;
    };
    auto hint = [](QString text) {
        auto label = new QLabel(text);
        label->setWordWrap(true);
        label->setObjectName("tiny");
        return label;
    };
    top->addWidget(new QLabel("Quay origin"));
    QSpinBox *anchor[3];
    for (int i = 0; i < 3; ++i) {
        auto axis = QString("XYZ").mid(i, 1);
        anchor[i] = spin(axis, s.origin[i], -30000000, 30000000, axis);
        anchor[i]->setEnabled(!existing);
        top->addWidget(anchor[i]);
    }
    auto cols = spin("Columns", s.columns, 1, 12, "Plots");
    auto rows = spin("Rows", s.rows, 1, 5, "Rows");
    top->addWidget(cols);
    top->addWidget(rows);
    auto main = new QHBoxLayout;
    main->setSpacing(15);
    layout->addLayout(main, 1);
    auto form = new QFormLayout;
    form->setVerticalSpacing(4);
    main->addLayout(form, 2);
    auto field = [&](QString name, QString label, int v, int lo, int hi) {
        auto spinbox = spin(name, v, lo, hi);
        form->addRow(label, spinbox);
        return spinbox;
    };
    auto list = [&](QString name, QString label, QStringList choices, int value) {
        auto combo = new QComboBox;
        combo->setObjectName("district" + name);
        combo->addItems(choices);
        combo->setCurrentIndex(value);
        form->addRow(label, combo);
        return combo;
    };
    auto raise = field("Raise", "Quay lift", s.raise, -4, 8);
    auto width = field("Width", "Street width", 2 * s.half + 1, 3, 11);
    width->setSingleStep(2);
    auto route = list("Route", "Main street", {"Paved", "Tram line", "Canal with crossings"}, s.route);
    auto rise = field("Rise", "Rise per row", s.rise, 0, 4);
    auto depth = field("Depth", "Fill depth", s.depth, 1, 16);
    auto setback = field("Setback", "Front setback", s.setback, 1, 4);
    auto planting = list("Planting", "Courtyards", {"Oak and grass", "Tropical", "Spruce"}, s.planting);
    auto floors = field("Floors", "House floors", s.floors, 1, 4);
    auto limit = field("Limit", "Floor limit", s.limit, 1, 4);
    auto roof =
        list("Roof", "Roof", {"Spruce", "Brick", "Dark prismarine", "Deepslate tile", "Cherry"}, s.roof);
    auto gate = new QCheckBox("Fixed historic gatehouse");
    gate->setObjectName("districtGate");
    gate->setChecked(s.gate);
    gate->setEnabled(!existing);
    form->addRow(gate);
    auto protect = new QCheckBox("Protect current selection");
    protect->setObjectName("districtProtect");
    protect->setEnabled(e.w.selection.has_value() && s.landmarks.size() < 128);
    form->addRow(protect);
    auto zones = new QComboBox;
    zones->setObjectName("districtLandmarks");
    zones->addItem("Preserve all landmarks");
    for (auto b : s.landmarks)
        zones->addItem("Unlock " + coords(b.lo, ", "));
    zones->setVisible(!s.landmarks.empty());
    form->addRow(zones);
    form->addRow(hint("The quay runs east. Rows climb south. Uncheck a plot for a courtyard. "
                      "Auto uses the House floors setting."));
    auto right = new QVBoxLayout;
    main->addLayout(right, 4);
    auto map = new MapPreview(proposal);
    right->addWidget(map, 3);
    right->addWidget(hint("Purple marks preserved cells. Red marks replacements and obstructions. Select a "
                          "row to trace the proposed access."));
    auto accessOptions = new QHBoxLayout;
    right->addLayout(accessOptions);
    auto doors = new QCheckBox("Open wooden doors");
    doors->setObjectName("districtDoors");
    auto ladders = new QCheckBox("Use ladders");
    ladders->setObjectName("districtLadders");
    for (auto option : {doors, ladders}) {
        option->setChecked(true);
        accessOptions->addWidget(option);
    }
    auto trace = new QPushButton("Trace in model");
    trace->setObjectName("districtTrace");
    trace->setToolTip(
        "Close this preview and show the proposed route over the current design without applying changes.");
    accessOptions->addWidget(trace);
    auto table = new QTableWidget;
    table->setObjectName("districtTable");
    table->setAccessibleName("Plots and crossings");
    table->setVerticalScrollMode(QAbstractItemView::ScrollPerPixel);
    table->setColumnCount(6);
    table->verticalHeader()->hide();
    table->setHorizontalHeaderLabels(
        {"Plot", "Floors", "Entrance / crossing", "Base edits", "Exterior", "Interior"});
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
    table->horizontalHeader()->setSectionResizeMode(2, QHeaderView::Stretch);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setSelectionMode(QAbstractItemView::SingleSelection);
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    right->addWidget(table, 4);
    auto routeSummary = hint({});
    routeSummary->setObjectName("districtAccess");
    right->addWidget(routeSummary);
    auto zoning = new QHBoxLayout;
    right->addLayout(zoning);
    auto plotName = new QLabel("Plot");
    auto use = new QComboBox;
    use->setObjectName("districtUse");
    use->addItems({"House", "Shopfront", "Workshop", "Garden"});
    auto offset = spin("PlotSetback", 0, 0, 4, "Setback");
    auto cap = spin("PlotLimit", 0, 0, 4, "Limit");
    offset->setSpecialValueText("Setback · Auto");
    cap->setSpecialValueText("Limit · Auto");
    zoning->addWidget(plotName);
    zoning->addWidget(use);
    zoning->addWidget(offset);
    zoning->addWidget(cap);
    auto summary = new QLabel;
    summary->setObjectName("districtSummary");
    summary->setTextFormat(Qt::PlainText);
    summary->setWordWrap(true);
    summary->setMinimumHeight(50);
    layout->addWidget(summary);
    auto bottom = new QHBoxLayout;
    layout->addLayout(bottom);
    auto replace = new QCheckBox("Allow replacements and excavation");
    replace->setObjectName("districtReplace");
    bottom->addWidget(replace);
    bottom->addStretch();
    auto button = [&](QString name, QString text) {
        auto b = new QPushButton(text);
        b->setAutoDefault(false);
        b->setObjectName("district" + name);
        bottom->addWidget(b);
        return b;
    };
    auto cancel = button("Cancel", "Cancel");
    auto detach = button("Detach", "Detach");
    detach->setEnabled(existing);
    detach->setToolTip("Keep the blocks and remove district controls. You can undo this edit.");
    auto review = button("Preview", "Preview changes");
    auto apply = button("Apply", existing ? "Update district" : "Create district");
    bool ready = false, detaching = false;
    auto enable = [&] { apply->setEnabled(ready && (!replace->isVisibleTo(&d) || replace->isChecked())); };
    auto invalidate = [&] {
        ready = false;
        trace->setEnabled(false);
        routeSummary->clear();
        replace->setChecked(false);
        replace->hide();
        apply->setEnabled(false);
        summary->setText("Preview again to inspect the revised streets and plots.");
    };
    auto selectedPlot = [&] {
        auto item = table->item(table->currentRow(), 0);
        return item && item->data(Qt::UserRole).isValid() ? item->data(Qt::UserRole).toInt() : -1;
    };
    auto selectPlot = [&] {
        int k = selectedPlot();
        QSignalBlocker a(use), b(offset), c(cap);
        use->setEnabled(k >= 0);
        auto lot = s.plots.value(k);
        offset->setEnabled(k >= 0 && lot.build);
        cap->setEnabled(k >= 0 && lot.build);
        plotName->setText(k >= 0 ? QString("%1%2").arg(QChar('A' + k / 16)).arg(k % 16 + 1) : "Plot");
        use->setCurrentIndex(lot.build ? lot.zone : 3);
        offset->setValue(lot.setback);
        cap->setValue(lot.limit);
        map->selected = table->currentRow();
        map->update();
        if (map->selected < 0 || map->selected >= proposal.impacts.size())
            return;
        const auto &impact = proposal.impacts[map->selected];
        const auto &path = impact.access;
        trace->setEnabled(ready && impact.base.valid());
        QString status = impact.name + " · ";
        if (!impact.base.valid())
            status += "Garden";
        else if (path.length < 0)
            status += path.reason;
        else {
            status += QString("%1 horizontal steps · %2 ladder steps · destination %3")
                          .arg(path.length)
                          .arg(path.vertical)
                          .arg(coords(path.path.last(), ", "));
            if (path.obstacle)
                status += " · Inspect " + coords(*path.obstacle, ", ");
            if (!path.uncertain.isEmpty())
                status += " · Check partial block at " + coords(path.uncertain.first(), ", ");
        }
        routeSummary->setText(ready ? status : QString());
    };
    auto render = [&] {
        int old = table->currentRow();
        QSignalBlocker stop(table);
        table->setRowCount(0);
        table->setRowCount(proposal.impacts.size());
        for (int i = 0; i < proposal.impacts.size(); ++i) {
            const auto &impact = proposal.impacts[i];
            auto text = [&](int column, QString value) {
                auto item = new QTableWidgetItem(value);
                item->setToolTip(value);
                table->setItem(i, column, item);
                return item;
            };
            auto index = text(0, impact.name);
            auto coord = coords(impact.at, ", ");
            if (!impact.crossing) {
                int j = i - proposal.crossings;
                int row = j / s.columns, col = j % s.columns, k = row * 16 + col;
                auto plot = s.plots.value(k);
                index->setData(Qt::UserRole, k);
                index->setCheckState(plot.build ? Qt::Checked : Qt::Unchecked);
                auto levels = spin("Plot" + QString::number(k), plot.floors, 0, 4);
                levels->setSpecialValueText("Auto");
                table->setCellWidget(i, 1, levels);
                QObject::connect(levels, &QSpinBox::valueChanged, &d, [&, k](int n) {
                    s.plots[k].floors = n;
                    invalidate();
                });
                if (existing && row < initial.rows && col < initial.columns && plot.build &&
                    initial.plots.value(k).build) {
                    auto old = initial.entrance(row, col);
                    if (old != impact.at)
                        coord = coords(old, ", ") + " → " + coord;
                }
            }
            text(2, coord);
            text(3, QString::number(impact.foundation));
            text(4, !impact.base.valid() ? "Garden"
                    : impact.obstructed  ? QString("%1 blocked").arg(impact.obstructed)
                                         : "Clear");
            auto interior = text(5, impact.crossing || !impact.base.valid() ? "—"
                                    : impact.access.length < 0              ? "Blocked"
                                    : impact.access.uncertain.isEmpty()     ? "Reachable"
                                                                            : "Check");
            if (!impact.access.reason.isEmpty())
                interior->setToolTip(impact.access.reason);
        }
        map->anchor = s.origin;
        table->setCurrentCell(old >= 0 && old < table->rowCount() ? old : proposal.crossings, 0);
        // The layout can shrink as soon as the route summary appears.
        // Keep the plot that the controls refer to in view.
        QTimer::singleShot(0, table, [table] {
            if (auto item = table->currentItem())
                table->scrollToItem(item, QAbstractItemView::PositionAtTop);
        });
        selectPlot();
    };
    auto preview = [&] {
        invalidate();
        try {
            if (width->value() % 2 == 0)
                fail("Choose an odd street width for the center line.");
            for (int i = 0; i < 3; ++i)
                s.origin[i] = anchor[i]->value();
            s.columns = cols->value();
            s.rows = rows->value();
            s.half = width->value() / 2;
            s.raise = raise->value();
            s.rise = rise->value();
            s.depth = depth->value();
            s.floors = floors->value();
            s.limit = limit->value();
            s.roof = roof->currentIndex();
            s.setback = setback->value();
            s.route = route->currentIndex();
            s.planting = planting->currentIndex();
            s.gate = gate->isChecked();
            s.landmarks = initial.landmarks;
            if (zones->currentIndex() > 0)
                s.landmarks.removeAt(zones->currentIndex() - 1);
            if (protect->isChecked() && e.w.selection && !s.landmarks.contains(*e.w.selection))
                s.landmarks.append(*e.w.selection);
            proposal =
                planDistrict(s, e.w, site.get(), prior, existing, {doors->isChecked(), ladders->isChecked()});
            render();
            QString text =
                QString(
                    "%1 buildings  ·  %2 crossings  ·  %3 edits  ·  %4 new grading cells  ·  %5 excavation "
                    " ·  %6 preserved")
                    .arg(proposal.houses)
                    .arg(proposal.crossings)
                    .arg(proposal.writes.size())
                    .arg(proposal.fill)
                    .arg(proposal.excavation)
                    .arg(proposal.locked);
            if (proposal.conflicts)
                text += QString("\n%1 existing blocks affected, first at %2. ")
                            .arg(proposal.conflicts)
                            .arg(coords(proposal.first, ", "));
            if (proposal.warning)
                text += QString("%1 entrance or crossing cells obstructed. ").arg(proposal.warning);
            if (proposal.failedRoutes)
                text += QString("\n%1 interior routes blocked. Select a row to locate the obstruction.")
                            .arg(proposal.failedRoutes);
            if (!proposal.warning && !proposal.failedRoutes && !proposal.conflicts)
                text +=
                    "\nStreet and upper landings checked. Verify doors, water, ladders and rails in game.";
            bool blocked = proposal.warning || proposal.failedRoutes;
            replace->setText(blocked ? "Accept conflicts and blocked access"
                                     : "Allow replacements and excavation");
            replace->setVisible(proposal.conflicts || blocked);
            summary->setText(text);
            ready = true;
            selectPlot();
            enable();
        } catch (const std::exception &ex) {
            summary->setText(ex.what());
        }
    };
    QObject::connect(table, &QTableWidget::itemChanged, &d, [&](QTableWidgetItem *item) {
        if (!item || item->column() || !item->data(Qt::UserRole).isValid())
            return;
        s.plots[item->data(Qt::UserRole).toInt()].build = item->checkState() == Qt::Checked;
        selectPlot();
        invalidate();
    });
    QObject::connect(table, &QTableWidget::currentCellChanged, &d, selectPlot);
    auto changePlot = [&] {
        int k = selectedPlot();
        if (k < 0)
            return;
        auto &lot = s.plots[k];
        lot.build = use->currentIndex() != 3;
        if (lot.build)
            lot.zone = use->currentIndex();
        lot.setback = offset->value();
        lot.limit = cap->value();
        QSignalBlocker stop(table);
        table->item(table->currentRow(), 0)->setCheckState(lot.build ? Qt::Checked : Qt::Unchecked);
        selectPlot();
        invalidate();
    };
    QObject::connect(use, &QComboBox::currentIndexChanged, &d, changePlot);
    QObject::connect(offset, &QSpinBox::valueChanged, &d, changePlot);
    QObject::connect(cap, &QSpinBox::valueChanged, &d, changePlot);
    for (auto b : d.findChildren<QSpinBox *>())
        QObject::connect(b, &QSpinBox::valueChanged, &d, invalidate);
    for (auto b : d.findChildren<QComboBox *>())
        QObject::connect(b, &QComboBox::currentIndexChanged, &d, invalidate);
    QObject::connect(trace, &QPushButton::clicked, &d, [&] {
        if (ready && map->selected >= 0 && map->selected < proposal.impacts.size()) {
            showRoute(e, proposal.impacts[map->selected].access);
            d.reject();
        }
    });
    for (auto b : {gate, protect, doors, ladders})
        QObject::connect(b, &QCheckBox::toggled, &d, invalidate);
    QObject::connect(replace, &QCheckBox::toggled, &d, enable);
    QObject::connect(review, &QPushButton::clicked, &d, preview);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(detach, &QPushButton::clicked, &d, [&] {
        detaching = true;
        d.accept();
    });
    QObject::connect(apply, &QPushButton::clicked, &d, &QDialog::accept);
    preview();
    if (!d.exec())
        return;
    if (detaching) {
        e.apply("Detach district", [&] { e.w.extensions.remove(districtKey); });
    } else if (ready && apply->isEnabled()) {
        e.apply("Waterfront district", [&] {
            generated::write(e.w, proposal.writes);
            e.w.extensions[districtKey] = encodeDistrict(s, proposal.owned);
            e.w.selection = proposal.extent;
        });
        if (e.w.selection == proposal.extent)
            e.v->fit(false);
    }
}
