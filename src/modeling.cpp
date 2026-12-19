#include "modeling.h"
#include "editor.h"
#include "site.h"
#include "metadata.h"
#include "placement.h"

namespace generated {
void store(Tag &t, const Map<EditCell> &owned, const QList<Id> &profile) {
    if (owned.size() > 500000)
        fail("Limit this revision to 500,000 managed cells.");
    auto &palette = t["Palette"] = Tag::array(8);
    QHash<Id, quint16> codes;
    auto code = [&](Id id) {
        if (!codes.contains(id)) {
            codes.insert(id, quint16(palette.list.size()));
            palette.list.emplace_back(nameOf(id));
        }
        return codes.value(id);
    };
    auto &data = t["Cells"] = Tag::scalar(7);
    QDataStream out(&data.bytes, QIODevice::WriteOnly);
    for (auto id : profile)
        out << code(id);
    for (const auto &[p, c] : owned)
        out << qint32(p.x) << qint32(p.y) << qint32(p.z) << code(c.before.block) << code(c.after.block)
            << quint8(c.before.clear | (c.after.clear << 1));
}

Map<EditCell> restore(const Tag &t, QList<Id> *profile, int size) {
    auto valid = [](bool ok) {
        if (!ok)
            fail("Invalid generated cell record.");
    };
    valid(size >= 0 && size <= 4096 && (profile || !size));
    Map<EditCell> owned;
    QList<Id> palette;
    for (const auto &entry : t.at("Palette").list) {
        valid(palette.size() < 65536 && !entry.str.isEmpty());
        palette.append(block(entry.str));
    }
    const auto &data = t.at("Cells").bytes;
    const auto length = data.size() - 2 * size;
    valid(length >= 0 && length % 17 == 0 && length / 17 <= 500000);
    QDataStream in(data);
    auto id = [&] {
        quint16 index;
        in >> index;
        valid(index < palette.size());
        return palette[index];
    };
    for (int i = 0; i < size; ++i)
        profile->append(id());
    while (!in.atEnd()) {
        qint32 x, y, z;
        in >> x >> y >> z;
        const Pos p(x, y, z);
        const auto before = id(), after = id();
        quint8 flags;
        in >> flags;
        valid(legal(p) && flags < 4 && in.status() == QDataStream::Ok);
        owned[p] = {{before, bool(flags & 1)}, {after, bool(flags & 2)}};
    }
    return owned;
}

void write(World &w, const Map<Cell> &writes) {
    // Pack excavation cells by section. One region per block makes broad cuts
    // slow to inspect and would inflate the exported dimensions.
    Map<Box> excavation;
    Set restore;
    for (const auto &[p, cell] : writes) {
        w.put(p, cell.block);
        if (cell.clear != w.intent.clears(p)) {
            if (cell.clear)
                excavation[section(p)].add(p);
            else
                restore.insert(p);
        }
    }
    if (!restore.empty()) {
        PlacementIntent kept;
        Set broad;
        for (auto r : std::as_const(w.intent.regions)) {
            if (r.area.volume() > 4096) {
                for (auto p : restore)
                    if (r.covers(p))
                        broad.insert(p);
            } else {
                int i = 0;
                bool changed = false;
                r.area.each([&](Pos p) {
                    if (restore.contains(p) && r.covers(p)) {
                        if (r.mask.isEmpty())
                            r.mask.fill(true, int(r.area.volume()));
                        r.mask.clearBit(i);
                        changed = true;
                    }
                    ++i;
                });
                if (changed && !r.mask.count(true))
                    continue;
            }
            kept.regions.append(std::move(r));
        }
        w.intent = std::move(kept);
        for (auto p : broad)
            w.intent.mark({p, p}, false);
    }
    for (const auto &[chunk, area] : excavation) {
        IntentRegion r{"Grade", area};
        r.mask.resize(qsizetype(area.volume()));
        int i = 0;
        area.each([&](Pos p) {
            auto it = writes.find(p);
            r.mask.setBit(i++, it != writes.end() && it->second.clear && !w.intent.clears(p));
        });
        w.intent.regions.append(r);
    }
}
} // namespace generated

namespace {
constexpr int maxSide = 63, maxCells = 250000;
constexpr auto key = "Modeling";
using generated::Cell;
using generated::EditCell;
enum Route { Generic, Road, Railway, Bridge, Tunnel, Canal, Aqueduct };
struct Joint {
    QString path;
    int point = 0; // -1 always follows the far endpoint, including after point insertion.
};
constexpr const char *jointKey[] = {"StartJoint", "EndJoint"};
struct PathModel {
    QString uid = metadata::uid(), name = "New path";
    QList<Pos> points;
    int width = 5, height = 1, lift = 0, depth = 4, cut = 2;
    bool smooth = false, grade = false, follow = true, steps = false;
    int route = Generic, clearance = 3;
    int bays = 0; // Zero preserves the original eight-cell spacing.
    bool fixed = false;
    std::array<Pos, 2> abutments{};
    std::array<Joint, 2> joints;
    Id fill = block("dirt");
    QList<Id> profile; // Bottom row first, looking along positive Z.
    Map<EditCell> owned;
};

// Store exact local state names in a shared palette. Runtime Ids aren't stable
// across sessions, and a Tag per block would dominate undo memory on large roads.
Tag pack(const PathModel &m) {
    Tag t;
    t["Version"] = 1;
    t["Name"] = m.name;
    t["Width"] = m.width;
    t["Height"] = m.height;
    t["Raise"] = m.lift;
    t["Depth"] = m.depth;
    t["Cut"] = m.cut;
    t["Smooth"] = m.smooth;
    t["Grade"] = m.grade;
    t["Follow"] = m.follow;
    if (m.steps)
        t["Steps"] = 1;
    t["Route"] = m.route;
    t["Clearance"] = m.clearance;
    if (m.bays)
        t["Bays"] = m.bays;
    if (m.fixed) {
        t["StartAbutment"] = metadata::point(m.abutments[0]);
        t["EndAbutment"] = metadata::point(m.abutments[1]);
    }
    for (int i = 0; i < 2; ++i)
        if (!m.joints[i].path.isEmpty()) {
            auto &joint = t[jointKey[i]];
            joint["Path"] = m.joints[i].path;
            joint["Point"] = m.joints[i].point;
        }
    t["Fill"] = nameOf(m.fill);
    auto &path = t["Path"] = Tag::array();
    for (auto p : m.points)
        path.list.push_back(metadata::point(p));
    generated::store(t, m.owned, m.profile);
    return t;
}

PathModel unpack(QString uid, const Tag &t) {
    auto valid = [](bool ok) {
        if (!ok)
            fail("Invalid or newer path record. Its blocks are still editable.");
    };
    valid(t.value("Version") == 1);
    PathModel m;
    m.uid = uid;
    m.name = t.text("Name");
    m.width = t.value("Width");
    m.height = t.value("Height");
    m.lift = t.value("Raise");
    m.depth = t.value("Depth");
    m.cut = t.value("Cut");
    m.smooth = t.value("Smooth");
    m.grade = t.value("Grade");
    m.follow = t.value("Follow");
    m.steps = t.value("Steps");
    m.route = t.value("Route");
    m.clearance = t.value("Clearance", 3);
    m.bays = t.value("Bays");
    valid(m.bays >= 0 && m.bays <= 4096);
    if (t.at("StartAbutment").type) {
        m.fixed = true;
        m.abutments = {metadata::point(t.at("StartAbutment")), metadata::point(t.at("EndAbutment"))};
    }
    for (int i = 0; i < 2; ++i)
        if (auto &joint = t.at(jointKey[i]); joint.type) {
            m.joints[i] = {joint.text("Path"), joint.value("Point")};
            valid(!m.joints[i].path.isEmpty() && m.joints[i].point >= -1 && m.joints[i].point < 128);
        }
    valid(m.route >= Generic && m.route <= Aqueduct && m.clearance >= 2 && m.clearance <= 12);
    m.fill = block(t.text("Fill"));
    valid(m.width >= 1 && m.height >= 1 && m.width <= maxSide && m.height <= maxSide && m.depth >= 0 &&
          m.depth <= 64 && m.cut >= 0 && m.cut <= 64 && m.lift >= -512 && m.lift <= 512);
    for (const auto &point : t.at("Path").list) {
        Pos p = metadata::point(point);
        valid(legal(p) && m.points.size() < 128);
        m.points.append(p);
    }
    m.owned = generated::restore(t, &m.profile, m.width * m.height);
    return m;
}

struct Column {
    double distance = 1e9;
    int index, y, turns;
};

// Rasterize the ribbon by projecting cell centers onto each segment. Using
// nearest segments, including round joins, avoids pinholes on diagonal roads.
Map<Column> ribbon(const PathModel &m, QList<Pos> &centerline) {
    if (m.points.size() < 2)
        fail("Enter at least two path points.");
    using V = glm::dvec3;
    Map<Column> columns;
    const int radius = m.width / 2 + 1;
    qint64 work = 0;
    auto segment = [&](V a, V b, bool start, bool end) {
        V delta = b - a;
        delta.y = 0;
        const auto length = glm::length(delta);
        if (length < .000001)
            return;
        const auto tangent = delta / length;
        V normal(tangent.z, 0, -tangent.x);
        const int turns =
            std::abs(tangent.z) >= std::abs(tangent.x) ? (tangent.z > 0 ? 0 : 2) : (tangent.x > 0 ? 3 : 1);
        if (m.route != Generic) {
            // A face-connected trace keeps rail corners and support piers on
            // the same centerline as the cross-sections, including diagonal runs.
            if (length > maxCells)
                fail("Shorten the route.");
            const int samples = int(std::ceil(length * 2.));
            for (int i = 0; i <= samples; ++i) {
                auto p = Pos(glm::round(a + (b - a) * (double(i) / samples))) + Pos(0, m.lift, 0);
                if (!centerline.empty()) {
                    auto prev = centerline.last();
                    if (p.x == prev.x && p.z == prev.z) {
                        centerline.last() = p;
                        continue;
                    }
                    if (p.x != prev.x && p.z != prev.z)
                        centerline.append(Pos(p.x, prev.y, prev.z));
                }
                centerline.append(p);
                if (centerline.size() > maxCells)
                    fail("Shorten the route.");
            }
        }
        // Keep candidate boxes narrow on long diagonals.
        const int steps = int(std::ceil(length / std::max(m.width, 8)));
        for (int j = 0; j < steps; ++j) {
            V u = a + delta * (double(j) / steps), v = a + delta * (double(j + 1) / steps);
            auto lo = Pos(glm::floor(glm::min(u, v))) - radius;
            auto hi = Pos(glm::ceil(glm::max(u, v))) + radius;
            work += qint64(hi.x - lo.x + 1) * (hi.z - lo.z + 1);
            if (work > 12000000)
                fail("Shorten the path or reduce its width to preview the sweep.");
            for (int z = lo.z; z <= hi.z; ++z)
                for (int x = lo.x; x <= hi.x; ++x) {
                    const V d(x - a.x, 0, z - a.z);
                    double along = glm::dot(d, tangent);
                    if ((start && along < -.5) || (end && along > length + .5))
                        continue;
                    double t = std::clamp(along / length, 0., 1.);
                    const double distance = glm::length(d - t * delta);
                    const int col = int(std::floor(std::copysign(distance, glm::dot(d, normal)) + .5)) +
                                    (m.width - 1) / 2;
                    if (col < 0 || col >= m.width)
                        continue;
                    auto &c = columns[{x, 0, z}];
                    if (distance < c.distance)
                        c = {distance, col, int(std::round(a.y + t * (b.y - a.y))) + m.lift, turns};
                }
            if (columns.size() * m.height > maxCells)
                fail("Reduce the path or profile to 250,000 cells.");
        }
    };
    for (int i = 1; i < m.points.size(); ++i) {
        V a = m.points[i - 1], b = m.points[i];
        if (a.x == b.x && a.z == b.z)
            fail("Adjacent points need distinct X or Z coordinates.");
        const bool start = i == 1, end = i + 1 == m.points.size();
        V prev = start ? 2. * a - b : V(m.points[i - 2]);
        V next = end ? 2. * b - a : V(m.points[i + 1]);
        const auto run = std::hypot(b.x - a.x, b.z - a.z);
        const int steps = m.smooth ? std::max(1, int(std::ceil(run / 2.))) : 1;
        V last = a;
        for (int j = 1; j <= steps; ++j) {
            double t = double(j) / steps;
            V p = a + .5 * t *
                          ((b - prev) +
                           t * ((2. * prev - 5. * a + 4. * b - next) + t * (3. * (a - b) + next - prev)));
            p.y = a.y + (b.y - a.y) * t;
            segment(last, p, start && j == 1, end && j == steps);
            last = p;
        }
    }
    return columns;
}

enum Mark { Match, Added, Revised, Conflict, Skipped };
const QColor colors[] = {"#81919e", "#6fc9a1", "#83b0e8", "#eaae57", "#ef8078"};
struct Plan {
    Map<Cell> writes;
    Map<EditCell> owned;
    Map<Mark> footprint;
    std::map<QString, Tag> linked;
    Box extent;
    int conflicts = 0, skipped = 0, cleared = 0;
    int obstructions = 0, spill = 0, badLinks = 0;
    Pos caution{};
    bool warning() const { return obstructions || spill || badLinks; }
    void warn(int &kind, Pos p) {
        if (!warning())
            caution = p;
        ++kind;
        footprint[{p.x, 0, p.z}] = Skipped;
    }
    Pos first{};
    void mark(Pos p, Mark m) {
        auto &value = footprint[{p.x, 0, p.z}];
        value = std::max(m, value);
        if (m == Conflict && !conflicts++)
            first = p;
        if (m == Skipped)
            ++skipped;
    }
};

Plan preview(const World &w, const Survey *site, const PathModel &m, const Map<EditCell> &joins) {
    if (m.name.isEmpty())
        fail("Name this path.");
    if (!std::ranges::any_of(m.profile, [](auto v) { return v != 0; }))
        fail("Draw a profile or choose a preset.");
    QList<Pos> centerline;
    const auto columns = ribbon(m, centerline);
    if (m.grade && columns.size() * (m.depth + m.cut + m.height) > maxCells)
        fail("Reduce the grade area, depth or cut to 250,000 cells.");
    Plan plan;
    auto current = [&](Pos p) { return Cell{w.get(p), w.intent.clears(p)}; };
    auto blocked = [&](Pos p) {
        return isProtected(site, p) || w.tile(p) || (site && site->terrain.tile(p));
    };
    // Undo the previous sweep in memory. Only restore cells whose last generated
    // state is intact. Hand edits (including air) stay local to this path.
    Set exceptions;
    for (const auto &[p, record] : m.owned) {
        if (blocked(p) || current(p) != record.after) {
            exceptions.insert(p);
            plan.owned[p] = record;
            plan.mark(p, Skipped);
        } else if (!joins.contains(p)) {
            plan.writes[p] = record.baseline(site ? site->terrain.get(p) : Id(0));
        }
    }
    auto baseAt = [&](Pos p) {
        if (auto it = plan.writes.find(p); it != plan.writes.end())
            return it->second;
        return current(p);
    };
    auto effective = [&](Pos p, Cell c) {
        return c.block || c.clear || !site ? c.block : site->terrain.get(p);
    };
    auto result = [&](Pos p) { return effective(p, baseAt(p)); };
    auto place = [&](Pos p, Id id) {
        if (!legal(p))
            fail("This path exceeds the project limits.");
        plan.extent.add(p);
        if (exceptions.contains(p))
            return;
        // A shared crossing belongs to both paths. Retiring one arm must
        // leave the other arm intact, including its pre-construction surface.
        if (auto peer = joins.find(p);
            peer != joins.end() && current(p) == peer->second.after && id == peer->second.after.block) {
            plan.owned[p] = peer->second;
            plan.mark(p, Match);
            return;
        }
        auto before = baseAt(p);
        if (effective(p, before) == id) {
            plan.mark(p, Match);
            return;
        }
        if (blocked(p)) {
            plan.mark(p, Skipped);
            return;
        }
        Cell after{id,
                   id ? before.clear && current(p).clear : before.clear || (site && site->terrain.get(p))};
        plan.owned[p] = {before, after};
        if (current(p) == after) {
            plan.writes.erase(p);
            plan.mark(p, Match);
        } else {
            plan.writes[p] = after;
            plan.mark(p, m.owned.contains(p) && !joins.contains(p) ? Revised
                         : effective(p, before)                    ? Conflict
                                                                   : Added);
        }
    };
    QHash<int, Id> rotated;
    Set water;
    auto isWater = [](Id id) { return id && base(nameOf(id)) == "minecraft:water"; };
    auto isRail = [](Id id) { return id && base(nameOf(id)) == "minecraft:rail"; };
    const int center = (m.width - 1) / 2;
    const bool track = m.route == Railway && !m.grade && m.height > 1 && isRail(m.profile[m.width + center]);
    if (m.route != Generic && m.width < 3)
        fail("Use a route at least three blocks wide.");
    Map<Id> steps;
    if (m.route == Road && m.steps) {
        // Use the rounded deck surface, including bends, and face each step
        // uphill. A single cell cannot climb from two opposite directions.
        for (auto &p : centerline)
            if (auto col = columns.find({p.x, 0, p.z}); col != columns.end())
                p.y = col->second.y;
        for (int i = 1; i < centerline.size(); ++i) {
            auto a = centerline.at(i - 1), b = centerline.at(i);
            if (a.y > b.y)
                std::swap(a, b);
            if (b.y - a.y != 1)
                continue;
            auto dir = b.x > a.x ? "east" : b.x < a.x ? "west" : b.z > a.z ? "south" : "north";
            auto step = block(QString("stone_brick_stairs[facing=%1]").arg(dir));
            if (auto [it, inserted] = steps.emplace(b, step); !inserted && it->second != step)
                plan.warn(plan.badLinks, b);
        }
    }
    for (const auto &[xz, c] : columns) {
        for (int h = 0; h < m.height; ++h) {
            auto id = m.profile.at(h * m.width + c.index);
            if (track && h == 1 && c.index == center)
                continue;
            if (!m.grade && m.route == Tunnel && !id && h && h < m.height - 1) {
                Pos p(xz.x, c.y + h, xz.z);
                if (result(p))
                    place(p, 0);
            }
            if (!id)
                continue;
            if (m.follow && c.turns) {
                int k = c.turns * 65536 + id;
                if (!rotated.contains(k)) {
                    for (int i = 0; i < c.turns; ++i)
                        id = transformState(id, Transform::Rotate);
                    rotated.insert(k, id);
                }
                id = rotated.value(k);
            }
            Pos surface(xz.x, c.y + h, xz.z);
            if (auto step = steps.find(surface); step != steps.end())
                id = step->second;
            place(surface, id);
            if (isWater(id))
                water.insert(surface);
            if (!m.grade)
                continue;
            for (int y = 1; y <= m.depth; ++y) {
                Pos p = surface + y * dirs[3];
                if (effective(p, baseAt(p)))
                    break;
                place(p, m.fill);
            }
            for (int y = 1; y <= m.cut; ++y) {
                Pos p = surface + y * dirs[2];
                if (effective(p, baseAt(p)))
                    place(p, 0);
            }
            break;
        }
    }
    if (!m.grade && (m.route == Bridge || m.route == Aqueduct)) {
        const auto run = centerline.size() - 1;
        if (m.bays > run)
            fail("Choose at most one bay per centerline step.");
        const int spans = m.bays ? m.bays : run / 8;
        for (int support = 0; support <= spans; ++support) {
            int i = m.bays ? qRound(double(run) * support / spans) : support * 8;
            for (int depth = 1; depth <= m.depth; ++depth) {
                auto p = centerline[i] + depth * dirs[3];
                if (result(p))
                    break;
                place(p, m.fill);
            }
        }
    }
    if (track) {
        // Join each pair of consecutive track cells. A conventional rail can
        // either turn or climb at one cell, never both.
        Set laid;
        for (int i = 0; i < centerline.size(); ++i) {
            auto p = centerline[i] + dirs[2];
            if (!laid.insert(p).second) {
                plan.warn(plan.badLinks, p);
                continue;
            }
            QStringList faces;
            QString uphill;
            for (int j : {i - 1, i + 1})
                if (j >= 0 && j < centerline.size()) {
                    auto diff = centerline[j] + dirs[2] - p;
                    QString dir = diff.x > 0 ? "east" : diff.x < 0 ? "west" : diff.z > 0 ? "south" : "north";
                    faces.append(dir);
                    if (diff.y > 0)
                        uphill = dir;
                }
            QString shape;
            bool ns = faces.contains("north") || faces.contains("south");
            bool ew = faces.contains("east") || faces.contains("west");
            if (ns && ew) {
                shape = QString(faces.contains("north") ? "north_" : "south_") +
                        (faces.contains("east") ? "east" : "west");
                if (!uphill.isEmpty())
                    plan.warn(plan.badLinks, p);
            } else
                shape = uphill.isEmpty() ? (ew ? "east_west" : "north_south") : "ascending_" + uphill;
            auto id = block("rail[shape=" + shape + "]");
            place(p, id);
            if (!supportsFace(result(p + dirs[3]), dirs[2]) || result(p) != id)
                plan.warn(plan.badLinks, p);
        }
    }
    for (int i = 0; i < centerline.size(); ++i) {
        auto p = centerline.at(i);
        if (i && std::abs(p.y - centerline[i - 1].y) > 1)
            plan.warn(plan.badLinks, p);
        if (m.route == Canal || m.route == Aqueduct)
            continue;
        if (steps.contains(p) ? result(p) != steps.at(p) : !supportsFace(result(p), dirs[2]))
            plan.warn(plan.badLinks, p);
        for (int h = 1; h <= m.clearance; ++h) {
            auto q = p + h * dirs[2];
            auto id = result(q);
            if (id && !(h == 1 && track && isRail(id))) {
                plan.warn(plan.obstructions, q);
                break;
            }
        }
    }
    for (auto p : water) {
        for (int side : {0, 1, 3, 4, 5}) {
            auto id = result(p + dirs[side]);
            if (!isWater(id) && !supportsFace(id, -dirs[side])) {
                plan.warn(plan.spill, p);
                break;
            }
        }
    }
    if (!plan.extent.valid() || plan.owned.size() > maxCells)
        fail("Choose a non-empty profile and a smaller path.");
    for (const auto &[p, cell] : plan.writes) {
        if (!effective(p, cell))
            ++plan.cleared;
        if (!plan.owned.contains(p))
            plan.mark(p, Revised);
    }
    return plan;
}

using PathRecords = std::map<QString, PathModel>;

void resolveEndpoints(PathModel &m, const PathRecords &saved, const PathRecords &updated) {
    if (m.points.size() < 2)
        fail("Enter at least two path points.");
    for (int end = 0; end < 2; ++end) {
        auto &point = end ? m.points.last() : m.points.first();
        auto &joint = m.joints[end];
        Pos target = point + m.lift * dirs[2];
        if (!joint.path.isEmpty()) {
            auto lost = [&] {
                fail("Disconnected joint on " + m.name + " at " + coords(target, ", ") +
                     ". Relink or free the endpoint before editing.");
            };
            if (!saved.contains(joint.path))
                lost();
            const auto &old = saved.at(joint.path);
            const auto &peer = updated.contains(joint.path) ? updated.at(joint.path) : old;
            if (joint.point > 0 && old.points.size() != peer.points.size()) {
                // Inserting a control point must not silently retarget a crossing.
                const auto original = old.points.value(joint.point);
                if (peer.points.count(original) != 1)
                    lost();
                joint.point = peer.points.indexOf(original);
                if (joint.point <= 0)
                    lost();
            }
            if (peer.points.size() < 2 || joint.point >= peer.points.size() - 1)
                lost();
            target =
                (joint.point < 0 ? peer.points.last() : peer.points.at(joint.point)) + peer.lift * dirs[2];
        }
        if (m.fixed) {
            if (!joint.path.isEmpty() && target != m.abutments[end])
                fail("Disconnected joint on " + m.name + ". Moving to " + coords(target, ", ") +
                     " would break the fixed abutment at " + coords(m.abutments[end], ", ") + ".");
            target = m.abutments[end];
        }
        point = target - m.lift * dirs[2];
        if (!legal(point) || !legal(target))
            fail("A path endpoint exceeds the project limits.");
    }
}

template <class Lookup> void checkLandings(const PathModel &path, Lookup read) {
    for (int i = 0; i < 2; ++i) {
        if (path.joints[i].path.isEmpty())
            continue;
        auto p = (i ? path.points.last() : path.points.first()) + path.lift * dirs[2];
        if (!read(p))
            fail("Disconnected joint on " + path.name + " at " + coords(p, ", ") +
                 ". Restore the landing or free the endpoint.");
    }
}

// Follow references outward from the edited path. Rebuild dependent arms in
// dependency order against the staged scene, so retiring an old joint cannot
// leave a stray crossing or overwrite a hand-edited block on the other arm.
Plan previewPaths(const World &w, const Survey *site, PathModel &m, const PathRecords &saved) {
    QSet<QString> affected{m.uid};
    QList<QString> pending{m.uid};
    for (int i = 0; i < pending.size(); ++i)
        for (const auto &[id, path] : saved)
            if (!affected.contains(id) &&
                (path.joints[0].path == pending.at(i) || path.joints[1].path == pending.at(i))) {
                affected.insert(id);
                pending.append(id);
            }
    auto scene = metadata::snapshot(w);
    PathRecords updated;
    Plan result;
    while (!pending.empty()) {
        auto ready = std::ranges::find_if(pending, [&](const QString &id) {
            const auto &path = id == m.uid ? m : saved.at(id);
            return std::ranges::none_of(path.joints, [&](const Joint &j) {
                return affected.contains(j.path) && !updated.contains(j.path);
            });
        });
        if (ready == pending.end())
            fail("These endpoints form a cycle. Free one joint before linking the paths.");
        const auto id = *ready;
        pending.erase(ready);
        PathModel dependent;
        if (id != m.uid)
            dependent = saved.at(id);
        auto &path = id == m.uid ? m : dependent;
        resolveEndpoints(path, saved, updated);
        Map<EditCell> joins;
        for (const auto &[peerId, previous] : saved) {
            if (peerId == id)
                continue;
            const auto &peer = updated.contains(peerId) ? updated.at(peerId) : previous;
            if (peer.route == Generic && peer.joints[0].path != id && peer.joints[1].path != id &&
                path.joints[0].path != peerId && path.joints[1].path != peerId)
                continue;
            for (const auto &[p, record] : peer.owned)
                if (record.after.block && scene.get(p) == record.after.block)
                    joins.try_emplace(p, record);
        }
        auto part = preview(scene, site, path, joins);
        if (affected.size() == 1) {
            checkLandings(path, [&](Pos p) {
                auto at = part.writes.find(p);
                return at == part.writes.end() ? siteBlock(scene, site, p) : at->second.block;
            });
            return part;
        }
        generated::write(scene, part.writes);
        if (id == m.uid) {
            result = std::move(part);
            updated[id] = m;
            updated[id].owned = result.owned;
        } else {
            if (part.warning() && !result.warning())
                result.caution = part.caution;
            if (part.conflicts && !result.conflicts)
                result.first = part.first;
            result.conflicts += part.conflicts;
            result.skipped += part.skipped;
            result.obstructions += part.obstructions;
            result.badLinks += part.badLinks;
            result.spill += part.spill;
            result.extent.add(part.extent.lo);
            result.extent.add(part.extent.hi);
            for (const auto &[p, mark] : part.footprint)
                result.footprint[p] = std::max(result.footprint[p], mark);
            for (const auto &[p, cell] : part.writes)
                result.writes[p] = cell;
            dependent.owned.swap(part.owned);
            result.linked.emplace(id, pack(dependent));
            updated.emplace(id, std::move(dependent));
        }
        if (result.writes.size() > 500000)
            fail("Reduce the linked revision to 500,000 cells.");
    }
    result.cleared = 0;
    for (const auto &[p, cell] : result.writes)
        if (!siteBlock(scene, site, p))
            ++result.cleared;
    for (const auto &id : affected)
        checkLandings(updated.at(id), [&](Pos p) { return siteBlock(scene, site, p); });
    return result;
}

void apply(World &w, PathModel &m, Plan &plan) {
    generated::write(w, plan.writes);
    m.owned.swap(plan.owned);
    w.extensions[key][m.uid] = pack(m);
    for (auto &[id, record] : plan.linked)
        w.extensions[key][id] = std::move(record);
    w.selection = plan.extent;
}

struct ProfilePad : QWidget {
    PathModel &m;
    Assets &assets;
    std::function<Id()> brush;
    std::function<void()> changed;
    ProfilePad(PathModel &m, Assets &assets) : m(m), assets(assets) {
        setMinimumSize(245, 160);
        setObjectName("modelProfile");
        setCursor(Qt::CrossCursor);
    }
    int unit() const {
        return std::max(1, std::min({(width() - 6) / m.width, (height() - 6) / m.height, 40}));
    }
    QPoint origin() const { return {(width() - unit() * m.width) / 2, (height() - unit() * m.height) / 2}; }
    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.fillRect(rect(), QColor("#1a222b"));
        int n = unit();
        for (int j = 0; j < m.height; ++j)
            for (int i = 0; i < m.width; ++i) {
                QRect cell(origin() + QPoint(i * n, (m.height - 1 - j) * n), QSize(n, n));
                p.fillRect(cell.adjusted(0, 0, -1, -1),
                           i == (m.width - 1) / 2 ? QColor("#354d5c") : QColor("#28343f"));
                if (auto id = m.profile.value(i + j * m.width))
                    p.drawPixmap(cell, assets.icon(id));
            }
    }
    void edit(QMouseEvent *e) {
        auto q = e->pos() - origin();
        int i = q.x() / unit(), j = m.height - 1 - q.y() / unit();
        if (q.x() < 0 || q.y() < 0 || i >= m.width || j < 0)
            return;
        auto id = e->buttons() & Qt::RightButton ? Id(0) : brush();
        auto &cell = m.profile[i + j * m.width];
        if (cell == id)
            return;
        cell = id;
        changed();
    }
    void mousePressEvent(QMouseEvent *e) override { edit(e); }
    void mouseMoveEvent(QMouseEvent *e) override { edit(e); }
};

struct TopPad : QWidget {
    PathModel &m;
    Plan &plan;
    std::function<void()> changed;
    int drag = -1;
    double zoom = 1;
    QPointF origin;
    TopPad(PathModel &m, Plan &plan) : m(m), plan(plan) {
        setMinimumSize(315, 220);
        setObjectName("modelMap");
        setCursor(Qt::CrossCursor);
    }
    QPointF center(Pos p) const { return origin + zoom * QPointF(p.x, p.z); }
    void paintEvent(QPaintEvent *) override {
        Box b;
        for (const auto &[p, mark] : plan.footprint)
            b.add(p);
        for (Pos p : m.points)
            b.add(p);
        if (!b.valid())
            b.add({});
        if (drag < 0) {
            zoom = std::min((width() - 50.) / std::max(8, b.size().x),
                            (height() - 50.) / std::max(8, b.size().z));
            origin = QRectF(rect()).center() - .5 * zoom * QPointF(b.lo.x + b.hi.x, b.lo.z + b.hi.z);
        }
        QPainter painter(this);
        painter.fillRect(rect(), QColor("#1a222b"));
        const double n = std::max(1., zoom);
        for (const auto &[p, mark] : plan.footprint) {
            auto pos = center(p);
            painter.fillRect(QRectF(pos.x() - n * .5, pos.y() - n * .5, n, n), colors[mark]);
        }
        painter.setRenderHint(QPainter::Antialiasing);
        painter.setPen(QPen(Qt::white, 1, Qt::DashLine));
        for (int i = 1; i < m.points.size(); ++i)
            painter.drawLine(center(m.points[i - 1]), center(m.points[i]));
        painter.setPen(Qt::white);
        painter.setBrush(QColor("#243344"));
        for (int i = 0; i < m.points.size(); ++i) {
            auto pos = center(m.points[i]);
            painter.drawEllipse(pos, 10, 10);
            painter.drawText(QRectF(pos.x() - 12, pos.y() - 10, 24, 20), Qt::AlignCenter,
                             QString::number(i + 1));
        }
        painter.drawText(10, 18, "↑ N");
    }
    void mousePressEvent(QMouseEvent *e) override {
        for (int i = 0; i < m.points.size(); ++i)
            if (QLineF(e->position(), center(m.points[i])).length() < 12) {
                if (e->button() == Qt::RightButton) {
                    m.points.remove(i);
                    changed();
                } else
                    drag = i;
                return;
            }
        if (e->button() != Qt::LeftButton || m.points.size() >= 128)
            return;
        drag = m.points.size();
        m.points.append(m.points.empty() ? Pos(0) : m.points.last());
        mouseMoveEvent(e);
    }
    void mouseMoveEvent(QMouseEvent *e) override {
        if (drag < 0 || drag >= m.points.size())
            return;
        auto p = (e->position() - origin) / zoom;
        auto &v = m.points[drag];
        v.x = qRound(std::clamp(p.x(), -30000000., 30000000.));
        v.z = qRound(std::clamp(p.y(), -30000000., 30000000.));
        changed();
    }
    void mouseReleaseEvent(QMouseEvent *) override {
        drag = -1;
        update();
    }
};

void resizeProfile(PathModel &m, int w, int h) {
    QList<Id> cells(w * h, 0);
    // A one-row strip can be widened without repainting its edges.
    if (m.height == 1 && h == 1)
        for (int i = 0; i < w; ++i)
            cells[i] = i < w / 2 ? m.profile.first() : m.profile.last();
    for (int y = 0; y < std::min(h, m.height); ++y)
        for (int i = 0; i < m.width; ++i) {
            int x = i + (w - 1) / 2 - (m.width - 1) / 2;
            if (x >= 0 && x < w)
                cells[y * w + x] = m.profile[y * m.width + i];
        }
    if (m.route != Generic && m.width >= 3 && w >= 3) {
        // Moving the boundary columns retains the two banks of a widened
        // canal, while the central rail remains exactly one block wide.
        for (int y = 0; y < std::min(h, m.height); ++y)
            for (int x = 0; x < w; ++x) {
                int source = x == 0       ? 0
                             : x == w - 1 ? m.width - 1
                                          : std::clamp(x - (w - 1) / 2 + (m.width - 1) / 2, 1, m.width - 2);
                cells[y * w + x] =
                    m.route == Railway && y == 1 && x != (w - 1) / 2 ? 0 : m.profile[y * m.width + source];
            }
    }
    m.width = w;
    m.height = h;
    m.profile.swap(cells);
}
} // namespace

void showModeling(Editor &e) {
    const auto site = siteContext(e.w);
    PathModel m;
    Plan plan;
    QDialog d(&e);
    d.setObjectName("modelDialog");
    d.setWindowTitle("Paths and terrain");
    d.resize(QSize(890, 675).boundedTo(e.size() - QSize(32, 60)));
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(10);
    auto top = new QHBoxLayout;
    layout->addLayout(top);
    auto row = [](QBoxLayout *parent) {
        auto r = new QHBoxLayout;
        parent->addLayout(r);
        return r;
    };
    auto button = [](QString text, QString name) {
        auto b = new QPushButton(text);
        b->setObjectName(name);
        b->setAutoDefault(false);
        return b;
    };
    auto spin = [](QString name, int min, int max, QString prefix) {
        auto s = new QSpinBox;
        s->setObjectName(name);
        s->setRange(min, max);
        s->setPrefix(prefix + "  ");
        s->setKeyboardTracking(false);
        return s;
    };
    auto hint = [](QString text) {
        auto l = new QLabel(text);
        l->setObjectName("tiny");
        l->setWordWrap(true);
        return l;
    };
    auto saved = new QComboBox;
    saved->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
    saved->setMinimumContentsLength(14);
    saved->setObjectName("modelSaved");
    saved->addItem("New path");
    const auto records = e.w.extensions.value(key);
    for (const auto &[id, t] : records.fields)
        saved->addItem(t.text("Name"), id);
    auto name = new QLineEdit;
    name->setObjectName("modelName");
    name->setMaxLength(80);
    auto detach = button("Detach", "detachModel");
    detach->setToolTip("Keep the blocks and remove this editable path. This can be undone.");
    auto mode = new QComboBox;
    mode->setObjectName("modelMode");
    mode->addItems({"Sweep profile", "Grade terrain"});
    top->addWidget(saved);
    top->addWidget(name, 1);
    top->addWidget(detach);
    top->addWidget(mode);
    auto body = new QHBoxLayout;
    body->setSpacing(18);
    layout->addLayout(body, 1);
    auto left = new QVBoxLayout, right = new QVBoxLayout;
    body->addLayout(left, 4);
    body->addLayout(right, 5);
    auto material = [&](QString label) {
        auto combo = new QComboBox;
        combo->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
        combo->setMinimumContentsLength(10);
        combo->setObjectName(label);
        auto add = [&, combo](Id id) {
            if (id && combo->findData(id) < 0)
                combo->addItem(e.assets.icon(id), pretty(id), id);
        };
        add(e.v->selected);
        for (Id id : e.hotbar->items)
            add(id);
        for (auto path : {"dirt", "stone", "grass_block", "gravel", "stone_bricks", "cobblestone"})
            add(block(path));
        return combo;
    };
    auto paint = material("modelBrush"), fill = material("modelFill");
    auto preset = new QComboBox;
    preset->setObjectName("modelPreset");
    preset->setToolTip("Selection slice copies block states from the first vertical slice on the wider axis. "
                       "Attached data stays at the source.");
    preset->addItems({"Strip", "Wall", "Arch", "Gable", "Selection slice", "Road", "Railway", "Bridge",
                      "Tunnel", "Canal", "Aqueduct"});
    auto reset = button("Use preset", "modelReset");
    auto tools = row(left);
    tools->addWidget(paint, 1);
    tools->addWidget(preset);
    tools->addWidget(reset);
    auto profile = new ProfilePad(m, e.assets);
    left->addWidget(profile, 1);
    left->addWidget(hint("Draw the cross-section with the active block. Right-click to erase. The center "
                         "column follows the path."));
    auto sizing = row(left);
    auto width = spin("modelWidth", 1, maxSide, "Width"), height = spin("modelHeight", 1, maxSide, "Height");
    auto follow = new QCheckBox("Turn blocks");
    follow->setObjectName("modelFollow");
    follow->setToolTip(
        "Rotate directional blocks to the nearest cardinal heading. The initial profile faces along +Z.");
    sizing->addWidget(width);
    sizing->addWidget(height);
    sizing->addWidget(follow);
    auto grading = row(left);
    auto depth = spin("modelDepth", 0, 64, "Fill"), cut = spin("modelCut", 0, 64, "Cut");
    grading->addWidget(fill, 1);
    grading->addWidget(depth);
    grading->addWidget(cut);
    auto gradeNote = hint("Grade uses the first painted cell in each column. Fill down to solid ground and "
                          "clear the chosen height above.");
    left->addWidget(gradeNote);
    auto routeFields = row(left);
    auto route = new QComboBox;
    route->setObjectName("modelRoute");
    route->addItems({"Free profile", "Road", "Railway", "Bridge", "Tunnel", "Canal", "Aqueduct"});
    auto clearance = spin("modelClearance", 2, 12, "Headroom");
    routeFields->addWidget(route, 1);
    routeFields->addWidget(clearance);
    auto routeNote = hint({});
    left->addWidget(routeNote);
    auto steps = new QCheckBox("Stone brick stairs on rising centerline");
    steps->setObjectName("modelSteps");
    left->addWidget(steps);
    auto pathHeading = row(right);
    pathHeading->addWidget(new QLabel("Path  ·  X, Y, Z"));
    auto smooth = new QCheckBox("Smooth bends");
    smooth->setObjectName("modelSmooth");
    auto lift = spin("modelLift", -512, 512, "Raise");
    pathHeading->addStretch();
    pathHeading->addWidget(smooth);
    pathHeading->addWidget(lift);
    auto path = new QPlainTextEdit;
    path->setObjectName("modelPath");
    path->setMaximumHeight(96);
    path->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
    right->addWidget(path);
    auto endpoints = row(right);
    std::array<QComboBox *, 2> join{new QComboBox, new QComboBox};
    for (int end = 0; end < 2; ++end) {
        auto box = join[end];
        box->setObjectName(end ? "modelJoinEnd" : "modelJoin");
        box->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
        box->setMinimumContentsLength(12);
        box->setToolTip("Snap once copies a point. Link follows the saved path across grade edits.");
        endpoints->addWidget(box, 1);
    }
    auto bridge = row(left);
    auto bays = spin("modelBays", 0, 4096, "Bays");
    bays->setSpecialValueText("Piers every 8");
    auto fixed = new QCheckBox("Fix abutments");
    fixed->setObjectName("modelFixed");
    fixed->setToolTip("Pin both endpoints at their current coordinates while editing the deck.");
    bridge->addWidget(bays);
    bridge->addWidget(fixed);
    auto map = new TopPad(m, plan);
    right->addWidget(map, 1);
    right->addWidget(
        hint("Click to add points, drag to move or right-click to remove. Set heights above. "
             "Green adds, blue revises, amber replaces and red marks warnings or skipped cells."));
    auto info = new QLabel;
    info->setObjectName("modelSummary");
    info->setTextFormat(Qt::PlainText);
    info->setWordWrap(true);
    info->setMinimumHeight(36);
    layout->addWidget(info);
    auto actions = row(layout);
    auto replace = new QCheckBox("Allow replacements and excavation");
    replace->setObjectName("modelReplace");
    actions->addWidget(replace);
    actions->addStretch();
    auto cancel = button("Cancel", "modelCancel"), save = button("Create path", "modelApply");
    actions->addWidget(cancel);
    actions->addWidget(save);
    bool loading = false, valid = false, detaching = false;
    PathRecords paths;
    auto loadJoints = [&] {
        for (int end = 0; end < 2; ++end) {
            auto box = join[end];
            box->clear();
            QString label = end ? "End" : "Start";
            box->addItem(label + "  ·  Free");
            int selected = 0;
            for (bool link : {false, true})
                for (const auto &[id, other] : paths) {
                    if (id == m.uid)
                        continue;
                    for (int i = 0; i < other.points.size(); ++i) {
                        auto p = other.points.at(i) + other.lift * dirs[2];
                        int point = i + 1 == other.points.size() ? -1 : i;
                        int index = box->count();
                        box->addItem(QString("%1  ·  %2 %3  ·  %4  ·  %5")
                                         .arg(label, link ? "Link" : "Snap once to", other.name)
                                         .arg(i + 1)
                                         .arg(coords(p, ", ")),
                                     id);
                        box->setItemData(index, point, Qt::UserRole + 1);
                        box->setItemData(index, link, Qt::UserRole + 2);
                        if (link && id == m.joints[end].path && point == m.joints[end].point)
                            selected = index;
                    }
                }
            if (!selected && !m.joints[end].path.isEmpty()) {
                selected = box->count();
                box->addItem(label + "  ·  Missing joint");
            }
            box->setCurrentIndex(selected);
            box->setVisible(box->count() > 1);
        }
    };
    auto enable = [&] {
        save->setEnabled(valid && ((!plan.conflicts && !plan.warning()) || replace->isChecked()));
    };
    auto refresh = [&] {
        if (loading)
            return;
        valid = false;
        plan = {};
        m.name = name->text().trimmed();
        m.lift = lift->value();
        m.depth = depth->value();
        m.cut = cut->value();
        m.fill = fill->currentData().toUInt();
        m.grade = mode->currentIndex() == 1;
        m.follow = follow->isChecked();
        m.smooth = smooth->isChecked();
        m.route = route->currentIndex();
        steps->setVisible(m.route == Road);
        m.steps = m.route == Road && steps->isChecked();
        m.clearance = clearance->value();
        bool supports = !m.grade && (m.route == Bridge || m.route == Aqueduct);
        bays->setVisible(supports);
        fixed->setVisible(supports);
        m.bays = supports ? bays->value() : 0;
        gradeNote->setVisible(m.grade);
        fill->setVisible(m.grade || supports);
        depth->setVisible(m.grade || supports);
        cut->setVisible(m.grade);
        clearance->setVisible(m.route != Generic && m.route < Canal);
        routeNote->setVisible(m.route != Generic);
        routeNote->setText(
            m.route >= Canal     ? "Open ends and gaps can spill. Verify water flow in game."
            : m.route == Railway ? "Rail turns and slopes follow the centerline. Verify junctions in game."
            : m.route == Tunnel
                ? "Sweeping a tunnel clears its interior. Headroom checks follow the centerline."
            : supports ? "Set a bay count for evenly spaced piers between the abutments. Zero uses "
                         "eight-block spacing."
                       : "Headroom and steps are checked along the centerline.");
        replace->setChecked(false);
        try {
            QList<Pos> points;
            for (const auto &s : path->toPlainText().split('\n', Qt::SkipEmptyParts)) {
                if (s.trimmed().isEmpty())
                    continue;
                auto values = s.split(QRegularExpression("[,\\s]+"), Qt::SkipEmptyParts);
                if (values.size() != 3)
                    fail("Enter X, Y, Z as whole numbers on each line.");
                Pos p;
                for (int i = 0; i < 3; ++i) {
                    bool ok;
                    p[i] = values[i].toInt(&ok);
                    if (!ok)
                        fail("Path coordinates must be whole numbers.");
                }
                if (!legal(p) || points.size() >= 128)
                    fail("Use up to 128 points within ±30 million.");
                points.append(p);
            }
            m.points = points;
            bool pin = supports && fixed->isChecked();
            if (pin && !m.fixed && m.points.size() >= 2)
                m.abutments = {m.points.first() + m.lift * dirs[2], m.points.last() + m.lift * dirs[2]};
            m.fixed = pin && m.points.size() >= 2;
            plan = previewPaths(e.w, site.get(), m, paths);
            if (points != m.points) {
                QSignalBlocker stop(path);
                QStringList lines;
                for (auto point : m.points)
                    lines << coords(point, ", ");
                path->setPlainText(lines.join('\n'));
            }
            QString text =
                QString("%1 edits  ·  %2 cleared  ·  %3 replacements or cuts  ·  %4 untouched  ·  %5")
                    .arg(plan.writes.size())
                    .arg(plan.cleared)
                    .arg(plan.conflicts)
                    .arg(plan.skipped)
                    .arg(dims(plan.extent.size()));
            if (m.bays)
                text += QString("  ·  %1 bays").arg(m.bays);
            if (m.fixed)
                text += "\nFixed abutments at " + coords(m.abutments[0], ", ") + " and " +
                        coords(m.abutments[1], ", ") + ".";
            if (!plan.linked.empty()) {
                QStringList linked;
                for (const auto &[id, record] : plan.linked)
                    linked << record.text("Name");
                text += "\nAlso revises " + linked.join(", ") + ".";
            }
            if (plan.conflicts)
                text += "\nFirst conflict at " + coords(plan.first, ", ") + ".";
            if (plan.skipped)
                text += " Protected cells, block entities and hand edits stay in place.";
            if (plan.warning())
                text += QString("\n%1 blocked  ·  %2 grade or rail issues  ·  %3 spill risks  ·  First at %4")
                            .arg(plan.obstructions)
                            .arg(plan.badLinks)
                            .arg(plan.spill)
                            .arg(coords(plan.caution, ", "));
            info->setText(text);
            valid = true;
        } catch (const std::exception &ex) {
            info->setText(ex.what());
        }
        replace->setText(plan.warning() ? "Accept conflicts and route warnings"
                                        : "Allow replacements and excavation");
        replace->setVisible(plan.conflicts > 0 || plan.warning());
        enable();
        profile->update();
        map->update();
    };
    auto writePoints = [&] {
        QStringList lines;
        for (Pos point : m.points)
            lines << coords(point, ", ");
        QSignalBlocker stop(path);
        path->setPlainText(lines.join('\n'));
        refresh();
    };
    auto sizeFields = [&] {
        QSignalBlocker a(width), b(height);
        width->setValue(m.width);
        height->setValue(m.height);
    };
    profile->changed = refresh;
    profile->brush = [&] { return Id(paint->currentData().toUInt()); };
    map->changed = writePoints;
    auto choosePreset = [&] {
        int type = preset->currentIndex();
        const QSignalBlocker stopMode(mode), stopRoute(route);
        if (type >= 5) {
            m.route = type - 4;
            route->setCurrentIndex(m.route);
            mode->setCurrentIndex(0);
            m.width = m.route == Railway ? 3 : m.route == Tunnel || m.route == Bridge ? 7 : 5;
            m.height = m.route == Tunnel ? 5 : m.route == Road ? 1 : 2;
            m.profile.fill(0, m.width * m.height);
            auto deck = profile->brush();
            for (int i = 0; i < m.width; ++i) {
                bool edge = i == 0 || i == m.width - 1;
                m.profile[i] = deck;
                if (m.route == Railway && i == 1)
                    m.profile[i + m.width] = block("rail");
                if (m.route >= Canal)
                    m.profile[i + m.width] = edge ? deck : block("water");
                if (m.route == Bridge && edge)
                    m.profile[i + m.width] = deck;
                if (m.route == Tunnel)
                    for (int j = 1; j < m.height; ++j)
                        if (edge || j + 1 == m.height)
                            m.profile[i + j * m.width] = deck;
            }
        } else if (type == 4) {
            valid = false;
            enable();
            if (!e.w.selection) {
                info->setText("Select a cross-section before opening this dialog.");
                return;
            }
            auto box = *e.w.selection;
            int axis = box.size().x >= box.size().z ? 0 : 2;
            if (box.size()[axis] > maxSide || box.size().y > maxSide) {
                info->setText("Use a selection no wider or taller than 63 cells.");
                return;
            }
            m.width = box.size()[axis];
            m.height = box.size().y;
            m.profile.clear();
            for (int j = 0; j < m.height; ++j)
                for (int i = 0; i < m.width; ++i) {
                    auto p = box.lo + j * dirs[2];
                    p[axis] += i;
                    m.profile.append(e.w.get(p));
                }
        } else {
            m.width = type == 0 ? 5 : type == 1 ? 1 : 9;
            m.height = type == 0 ? 1 : type == 1 ? 5 : type == 2 ? 7 : 5;
            m.profile.fill(0, m.width * m.height);
            for (int i = 0; i < m.width; ++i) {
                int y = type == 3   ? 4 - std::abs(i - 4)
                        : type == 2 ? int(std::round(2. + std::sqrt(16. - (i - 4) * (i - 4))))
                                    : 0;
                int bottom = type == 1 ? 4 : type == 2 && (i == 0 || i == 8) ? 4 : y;
                for (int j = type == 2 && (i == 0 || i == 8) ? 0 : y; j <= std::max(y, bottom); ++j)
                    m.profile[j * m.width + i] = profile->brush();
            }
        }
        if (type < 5)
            route->setCurrentIndex(Generic);
        sizeFields();
        refresh();
    };
    auto load = [&] {
        loading = true;
        bool existing = saved->currentIndex() > 0;
        detach->setEnabled(existing);
        save->setText(existing ? "Update path" : "Create path");
        if (existing) {
            auto uid = saved->currentData().toString();
            m = unpack(uid, records.at(uid));
        } else {
            m = {};
            m.name = "Path " + QString::number(saved->count());
            Pos origin = e.w.selection ? e.w.selection->lo : e.v->planeOrigin;
            m.points = {origin, origin + Pos(0, 0, 12)};
            if (e.w.selection) {
                auto end = e.w.selection->hi;
                if (end.x != origin.x || end.z != origin.z)
                    m.points[1] = end;
            }
            m.profile.fill(profile->brush(), m.width * m.height);
        }
        bays->setValue(m.bays);
        fixed->setChecked(m.fixed);
        loadJoints();
        int linked = 0;
        for (const auto &[uid, path] : paths)
            for (const auto &joint : path.joints)
                linked += joint.path == m.uid;
        detach->setText(linked ? QString("Detach and free %1 joints").arg(linked) : "Detach");
        name->setText(m.name);
        mode->setCurrentIndex(m.grade);
        route->setCurrentIndex(m.route);
        clearance->setValue(m.clearance);
        preset->setCurrentIndex(m.route ? m.route + 4 : 0);
        lift->setValue(m.lift);
        depth->setValue(m.depth);
        cut->setValue(m.cut);
        if (fill->findData(m.fill) < 0)
            fill->addItem(e.assets.icon(m.fill), pretty(m.fill), m.fill);
        fill->setCurrentIndex(fill->findData(m.fill));
        smooth->setChecked(m.smooth);
        steps->setChecked(m.steps);
        follow->setChecked(m.follow);
        sizeFields();
        loading = false;
        writePoints();
    };
    auto resize = [&] {
        resizeProfile(m, width->value(), height->value());
        refresh();
    };
    QObject::connect(width, &QSpinBox::valueChanged, &d, resize);
    QObject::connect(height, &QSpinBox::valueChanged, &d, resize);
    QObject::connect(reset, &QPushButton::clicked, &d, choosePreset);
    QObject::connect(path, &QPlainTextEdit::textChanged, &d, refresh);
    for (int end = 0; end < 2; ++end)
        QObject::connect(join[end], &QComboBox::currentIndexChanged, &d, [&, end](int i) {
            if (loading || i < 0)
                return;
            auto box = join[end];
            if (i == 0) {
                m.joints[end] = {};
                refresh();
                return;
            }
            auto id = box->currentData().toString();
            if (!paths.contains(id))
                return;
            auto point = box->currentData(Qt::UserRole + 1).toInt();
            bool linked = box->currentData(Qt::UserRole + 2).toBool();
            m.joints[end] = linked ? Joint{id, point} : Joint{};
            const auto &other = paths.at(id);
            auto p =
                (point < 0 ? other.points.last() : other.points.at(point)) + (other.lift - m.lift) * dirs[2];
            if (m.points.empty())
                m.points.append(p);
            else
                (end ? m.points.last() : m.points.first()) = p;
            if (!linked) {
                QSignalBlocker stop(box);
                box->setCurrentIndex(0);
            }
            writePoints();
        });
    QObject::connect(name, &QLineEdit::textChanged, &d, refresh);
    for (auto box : {smooth, follow, fixed, steps})
        QObject::connect(box, &QCheckBox::toggled, &d, refresh);
    for (auto box : {depth, lift, cut, clearance, bays})
        QObject::connect(box, &QSpinBox::valueChanged, &d, refresh);
    for (auto box : {fill, mode, route})
        QObject::connect(box, &QComboBox::currentIndexChanged, &d, refresh);
    QObject::connect(replace, &QCheckBox::toggled, &d, enable);
    QObject::connect(saved, &QComboBox::currentIndexChanged, &d, [&] {
        try {
            load();
        } catch (const std::exception &ex) {
            d.reject();
            e.notify(ex.what());
        }
    });
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(detach, &QPushButton::clicked, &d, [&] {
        detaching = true;
        d.accept();
    });
    QObject::connect(save, &QPushButton::clicked, &d, &QDialog::accept);
    try {
        for (const auto &[id, record] : records.fields)
            paths.emplace(id, unpack(id, record));
        load();
    } catch (const std::exception &ex) {
        e.notify(ex.what());
        return;
    }
    if (!d.exec())
        return;
    if (detaching) {
        e.apply("Detach path", [&] {
            for (auto &[id, record] : e.w.extensions[key].fields)
                for (auto field : jointKey)
                    if (record.at(field).text("Path") == m.uid)
                        record.fields.erase(field);
            e.w.extensions[key].fields.erase(m.uid);
            if (e.w.extensions[key].fields.empty())
                e.w.extensions.remove(key);
        });
    } else if (save->isEnabled()) {
        e.apply(saved->currentIndex() ? "Update path" : "Create path", [&] { apply(e.w, m, plan); });
        if (e.w.selection == plan.extent)
            e.v->fit(false);
    }
}
