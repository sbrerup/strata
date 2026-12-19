#include "view.h"
#include "placement.h"
#include <bitset>

namespace {
const QString faces[] = {"east", "west", "up", "down", "south", "north"};
constexpr int sides[] = {0, 1, 4, 5};

// The same 26.3 support data works with or without a texture JAR. Negative
// entries index shared tables in the property order used by Registry.java.
int supportMask(Id id, const QString &path) {
    static const auto data = [] {
        QFile f(":/src/support.json");
        if (!f.open(QIODevice::ReadOnly))
            fail("Missing block support data");
        return QJsonDocument::fromJson(f.readAll()).object();
    }();
    static const auto masks = data.value("faces").toObject();
    int mask = masks.value(path).toInt();
    if (mask >= 0)
        return mask;
    const auto props = stateDefaults(id);
    const auto options = stateOptions(id);
    int index = 0;
    for (auto property = options.constBegin(); property != options.constEnd(); ++property) {
        const auto choices = property.value().toArray();
        auto it = std::find(choices.constBegin(), choices.constEnd(), props.value(property.key()));
        if (it == choices.constEnd())
            return 0;
        index = index * choices.size() + (it - choices.constBegin());
    }
    return data.value("variants").toArray().at(-1 - mask).toArray().at(index).toInt();
}

enum Kind { Other, Fence, NetherFence, Pane, Wall, Gate, Door, Bed };
struct Rule {
    Kind kind = Other;
    int mask = 0;
    int facing = 5;
    bool wallPost = false;
    bool connects() const { return kind >= Fence && kind <= Wall; }
};
Rule makeRule(Id id) {
    Rule r;
    if (!id)
        return r;
    auto name = base(nameOf(id));
    const auto path = name.mid(10);
    if (!name.startsWith("minecraft:") || !blockRegistry().contains(path)) {
        // Leave support decisions for unknown blocks to their source mod.
        r.mask = 64 | 128;
        return r;
    }
    r.mask = supportMask(id, path);
    if (path == "nether_brick_fence")
        r.kind = NetherFence;
    else if (path.endsWith("_fence"))
        r.kind = Fence;
    else if (path.endsWith("_pane") || path.endsWith("_bars"))
        r.kind = Pane;
    else if (path.endsWith("_wall"))
        r.kind = Wall;
    else if (path.endsWith("_fence_gate"))
        r.kind = Gate;
    else if (path.endsWith("_door"))
        r.kind = Door;
    else if (path.endsWith("_bed"))
        r.kind = Bed;
    if (r.kind == Bed || r.kind == Gate) {
        const auto facing = stateDefaults(id).value("facing");
        for (int i : sides)
            if (faces[i] == facing)
                r.facing = i;
    }
    r.wallPost = path.endsWith("torch") || path.endsWith("_sign") || path.endsWith("_banner") ||
                 path.endsWith("_pressure_plate") || path == "tripwire" || path == "cactus_flower";
    return r;
}
const Rule &rule(Id id) {
    static std::deque<std::optional<Rule>> rules;
    if (id >= rules.size())
        rules.resize(id + 1);
    if (!rules[id])
        rules[id] = makeRule(id);
    return *rules[id];
}

bool joins(Kind kind, const Rule &neighbor, int side) {
    if (neighbor.kind == kind || (neighbor.mask & (1 << (side ^ 1))))
        return true;
    if (neighbor.kind == Gate)
        return kind != Pane && neighbor.facing / 2 != side / 2;
    return (kind == Pane && neighbor.kind == Wall) || (kind == Wall && neighbor.kind == Pane);
}

// A long fence or pasted wall uses the same few states many times. Cache the
// resulting IDs by source, connected sides, tall sides and center post.
Id connectedState(Id id, int arms, int tall, bool post) {
    static QHash<quint32, Id> cache;
    auto key = (quint32(id) << 16) | (post << 12) | (tall << 6) | arms;
    if (auto it = cache.constFind(key); it != cache.cend())
        return it.value();
    auto props = stateDefaults(id);
    const auto before = props;
    bool wall = rule(id).kind == Wall;
    for (int i : sides) {
        bool join = arms & (1 << i);
        if (wall)
            props[faces[i]] = !join ? "none" : (tall & (1 << i)) ? "tall" : "low";
        else
            props[faces[i]] = join ? "true" : "false";
    }
    if (wall)
        props["up"] = post ? "true" : "false";
    auto out = before == props ? id : block(state(nameOf(id), props));
    cache.insert(key, out);
    return out;
}

template <class Read> Id connectedBlock(Pos p, Id id, const Read &visible) {
    auto kind = rule(id).kind;
    int arms = 0, tall = 0;
    for (int i : sides)
        if (joins(kind, rule(visible(p + dirs[i])), i))
            arms |= 1 << i;
    bool post = false;
    if (kind == Wall) {
        Id above = visible(p + dirs[2]);
        const auto &cap = rule(above);
        const auto upperWall = cap.kind == Wall ? stateDefaults(above) : Props{};
        if (cap.mask & (1 << 3))
            tall = arms;
        else if (!upperWall.empty())
            for (int i : sides)
                if (upperWall.value(faces[i]) != "none")
                    tall |= arms & (1 << i);
        constexpr int xPair = (1 << 0) | (1 << 1), zPair = (1 << 4) | (1 << 5);
        bool irregular = arms != xPair && arms != zPair && arms != (xPair | zPair);
        bool tallPair = (tall & xPair) == xPair || (tall & zPair) == zPair;
        post =
            irregular || upperWall.value("up") == "true" || (!tallPair && (cap.wallPost || (cap.mask & 128)));
    }
    return connectedState(id, arms, tall, post);
}

void updateColumn(World &w, Pos p, const Survey *site) {
    for (;;) {
        Id id = w.get(p);
        if (!rule(id).connects())
            return;
        auto kind = rule(id).kind;
        Id updated = connectedBlock(p, id, [&](Pos q) { return siteBlock(w, site, q); });
        if (id == updated)
            return;
        w.put(p, updated);
        // Only a wall may depend on the shape of the block above it.
        --p.y;
        if (kind != Wall || rule(w.get(p)).kind != Wall)
            return;
    }
}

} // namespace

BlockPair partner(Id id) {
    const auto &r = rule(id);
    if (r.kind != Door && r.kind != Bed)
        return {};
    auto props = stateDefaults(id);
    Pos offset{};
    if (r.kind == Door) {
        bool lower = props.value("half") == "lower";
        offset.y = lower ? 1 : -1;
        props["half"] = lower ? "upper" : "lower";
    } else {
        bool foot = props.value("part") == "foot";
        offset = dirs[r.facing] * (foot ? 1 : -1);
        props["part"] = foot ? "head" : "foot";
    }
    return {offset, block(state(nameOf(id), props))};
}

void previewConnections(Map<Id> &cells, const std::function<Id(Pos)> &visible) {
    for (auto &[p, id] : cells)
        if (autoConnects(id))
            id = connectedBlock(p, id, [&](Pos q) {
                auto i = cells.find(q);
                return i != cells.end() ? i->second : visible(q);
            });
}

bool autoConnects(Id id) {
    return rule(id).connects();
}

Id placementDefault(Id id) {
    const auto &name = nameOf(id);
    if (name.startsWith("minecraft:") && name.endsWith("_leaves") && stateOptions(id).contains("persistent"))
        return block(name + "[persistent=true]");
    return id;
}

bool supportsFace(Id id, Pos outward) {
    const int mask = rule(id).mask;
    for (int i = 0; i < 6; ++i)
        if (dirs[i] == outward && (mask & (1 << i)))
            return true;
    // The horizontal bits in support.json intentionally exclude full blocks
    // that fences don't connect to. They still hold ordinary attachments.
    if (!outward.y && (mask & (1 << 2))) {
        const auto n = base(nameOf(id)).mid(10);
        return n.endsWith("_leaves") || n.endsWith("shulker_box") || n == "pumpkin" ||
               n == "carved_pumpkin" || n == "jack_o_lantern" || n == "melon" || n == "barrier";
    }
    return false;
}

bool supportsCenter(Id id, bool underside) {
    return rule(id).mask & (underside ? 128 : 64);
}

bool solidSupport(Id id) {
    return rule(id).mask & 256;
}

bool rigidTop(Id id) {
    return rule(id).mask & 512;
}

void View::connectAt(Pos p) {
    updateConnectionsAt(w, p);
}

void updateConnectionsAt(World &w, Pos p) {
    auto site = siteContext(w);
    updateColumn(w, p, site.get());
    for (int i : sides)
        updateColumn(w, p + dirs[i], site.get());
    if (auto below = p + dirs[3]; rule(w.get(below)).kind == Wall)
        updateColumn(w, below, site.get());
}

void View::reconcileConnections() {
    if (connectBlocks)
        reconcileEditConnections(w, survey.get(), cut ? planeOrigin.y : 30000000);
}

void reconcileEditConnections(World &w, const Survey *survey, int ceiling) {
    if (!w.active)
        return;
    // Freeze the edit footprint before adding neighboring changes to this undo
    // transaction. Only scan sections touched by the edit and their borders.
    Map<std::bitset<4096>> edits;
    Set scan;
    for (const auto &[key, old] : w.active->changes) {
        auto at = w.chunks.find(key);
        const auto *now = at == w.chunks.end() ? nullptr : at->second.get();
        auto &mask = edits[key];
        for (int i = 0; i < 4096; ++i)
            if ((old ? old->cells[i] : 0) != (now ? now->cells[i] : 0))
                mask.set(i);
        if (mask.any()) {
            scan.insert(key);
            for (int i : {0, 1, 3, 4, 5})
                scan.insert(key + dirs[i]);
        }
    }
    auto changed = [&](Pos p) {
        auto it = edits.find(section(p));
        return it != edits.end() && it->second.test(offset(p));
    };
    for (Pos key : scan) {
        auto at = w.chunks.find(key);
        if (at == w.chunks.end())
            continue;
        const auto &chunk = at->second;
        for (int i = 0; i < 4096; ++i) {
            auto id = chunk->cells[i];
            if (!id || !rule(id).connects())
                continue;
            Pos p = key * 16 + local(i);
            if (p.y > ceiling)
                continue;
            bool affected = changed(p) || (rule(id).kind == Wall && changed(p + dirs[2]));
            for (int side : sides)
                affected = affected || changed(p + dirs[side]);
            if (affected)
                updateColumn(w, p, survey);
        }
    }
}

void View::brushCells(Pos p, Id id, bool paintOnly, const std::function<void(Pos, Id)> &place, bool preview,
                      QString *issue) {
    auto warn = [&](QString text) {
        if (issue)
            *issue = text;
        if (!preview && message)
            message(text);
    };
    // A mirrored stroke uses at most four orientations of its chosen block.
    // Reuse them and each paint substitution across cells and ghost frames.
    static Id material = 0;
    static QHash<quint32, Id> paint;
    static QHash<quint32, Id> reflections;
    if (material != id) {
        material = id;
        paint.clear();
        reflections.clear();
    }
    auto reflect = [&](Id value, Transform op) {
        quint32 key = (quint32(value) << 16) | quint32(op);
        if (!reflections.contains(key))
            reflections.insert(key, transformState(value, op));
        return reflections.value(key);
    };
    bool paired = pairBlocks && radius == 0 && (tool == Tool::Build || tool == Tool::Erase);
    auto put = [&](Pos q, Id v) {
        if (cut && q.y > planeOrigin.y)
            return;
        if (!paintOnly && !paired) {
            place(q, v);
            return;
        }
        Id old = visibleBlock(q);
        if (paintOnly && !old)
            return;
        if (paintOnly && preservePaint && v) {
            quint32 key = (quint32(old) << 16) | v;
            if (!paint.contains(key))
                paint.insert(key, replaceState(old, v));
            v = paint.value(key);
        }
        if (paired) {
            auto pair = partner(v);
            auto existing = partner(old);
            auto other = q + (pair.other ? pair.offset : existing.offset);
            if (pair.other) {
                if (!legal(other) || (cut && other.y > planeOrigin.y)) {
                    warn("Both halves must fit within visible layers");
                    return;
                }
                if (old == v && visibleBlock(other) == pair.other)
                    return;
                if (old || visibleBlock(other)) {
                    warn("Door or bed placement needs two empty blocks");
                    return;
                }
                place(other, pair.other);
            } else if (existing.other && visibleBlock(other) &&
                       resolvedState(visibleBlock(other)) == existing.other) {
                if (cut && other.y > planeOrigin.y) {
                    warn("Show both halves before editing this block");
                    return;
                }
                place(other, 0);
            }
        }
        place(q, v);
    };
    put(p, id);
    auto flip = [&](Pos q, Id v) {
        q.z = mirrorTwice.z - q.z;
        put(q, reflect(v, Transform::MirrorZ));
    };
    if (mirrorZ && 2 * p.z != mirrorTwice.z)
        flip(p, id);
    if (mirrorX && 2 * p.x != mirrorTwice.x) {
        p.x = mirrorTwice.x - p.x;
        id = reflect(id, Transform::MirrorX);
        put(p, id);
        if (mirrorZ && 2 * p.z != mirrorTwice.z)
            flip(p, id);
    }
}
