#include "world.h"
#include "parts.h"
#include "details.h"
namespace {
QHash<QString, Id> ids{{"minecraft:air", 0}};
// Names never move once added. A background autosave can read the states in its
// snapshot while the editor adds new ones.
struct Names {
    std::array<std::unique_ptr<QString[]>, 256> pages;
    std::atomic_int count = 0;
    Names() { add("minecraft:air"); }
    void add(const QString &name) {
        auto &page = pages[count >> 8];
        if (!page)
            page = std::make_unique<QString[]>(256);
        page[count & 255] = name;
        ++count;
    }
    const QString &at(int id) const {
        if (id >= count)
            throw std::out_of_range("Unknown block state");
        return pages[id >> 8][id & 255];
    }
} names;
} // namespace
QString base(QString n) {
    return n.section('[', 0, 0);
}
Props properties(QString name) {
    Props out;
    for (auto kv : name.section('[', 1).section(']', 0, 0).split(',', Qt::SkipEmptyParts))
        out.insert(kv.section('=', 0, 0), kv.section('=', 1));
    return out;
}
QString state(QString name, Props props) {
    QStringList fields;
    for (auto [k, v] : props.asKeyValueRange())
        fields << k + "=" + v;
    name = base(name);
    if (!name.contains(':'))
        name.prepend("minecraft:");
    return name + (fields.isEmpty() ? QString() : "[" + fields.join(',') + "]");
}
Id block(QString name) {
    if (!name.contains(':'))
        name.prepend("minecraft:");
    if (name.contains('['))
        name = state(name, properties(name));
    if (auto it = ids.constFind(name); it != ids.cend())
        return *it;
    if (names.count >= 65536)
        fail("Too many distinct block states");
    Id id = names.count;
    names.add(name);
    ids.insert(name, id);
    return id;
}
const QString &nameOf(Id id) {
    return names.at(id);
}
int stateCount() {
    return names.count;
}
const QJsonObject &blockRegistry() {
    static const auto registry = [] {
        QFile file(":/src/registry.json");
        if (!file.open(QIODevice::ReadOnly))
            fail("Missing block registry");
        auto object = QJsonDocument::fromJson(file.readAll()).object();
        if (object.isEmpty())
            fail("Invalid block registry");
        return object;
    }();
    return registry;
}
QJsonObject stateOptions(Id id) {
    const auto &name = nameOf(id);
    if (!name.startsWith("minecraft:"))
        return {};
    return blockRegistry().value(base(name).mid(10)).toObject();
}
Props stateDefaults(Id id) {
    // Registry.java writes the default value first. Only expand vanilla states.
    static QHash<Id, Props> cache;
    if (auto it = cache.constFind(id); it != cache.cend())
        return it.value();
    Props props = properties(nameOf(id));
    const auto options = stateOptions(id);
    for (auto it = options.begin(); it != options.end(); ++it)
        if (!props.contains(it.key()))
            props.insert(it.key(), it.value().toArray().at(0).toString());
    cache.insert(id, props);
    return props;
}
Id resolvedState(Id id) {
    return block(state(nameOf(id), stateDefaults(id)));
}
Id replaceState(Id from, Id to) {
    // Replacing a block with itself is an intentional change of state.
    if (!from || !to || base(nameOf(from)) == base(nameOf(to)))
        return to;
    const auto source = stateOptions(from), target = stateOptions(to);
    if (source.isEmpty() || target.isEmpty())
        return to;
    const auto before = stateDefaults(from);
    auto after = properties(nameOf(to));
    for (auto [key, value] : before.asKeyValueRange()) {
        const auto values = target.value(key).toArray();
        if (!values.contains(value) || !source.value(key).toArray().contains(value))
            continue;
        if (values.first() == value)
            after.remove(key);
        else
            after[key] = value;
    }
    return block(state(nameOf(to), after));
}
Id transformState(Id id, Transform t) {
    const auto &name = nameOf(id);
    const auto options = stateOptions(id);
    if (options.isEmpty())
        return id;
    const auto type = base(name);
    if (type == "minecraft:fire" || type == "minecraft:chorus_plant" ||
        (t != Transform::Rotate && (type == "minecraft:anvil" || type.endsWith("_anvil"))))
        return id;
    const auto props = stateDefaults(id);
    static const QStringList compass{"north", "east", "south", "west"};
    auto turn = [&](QString dir) {
        int i = compass.indexOf(dir);
        if (i < 0)
            return dir;
        return compass[(t == Transform::Rotate ? i + 1 : (t == Transform::MirrorX ? 4 : 6) - i) % 4];
    };
    Props out;
    for (auto [k, old] : props.asKeyValueRange()) {
        if (!options.contains(k)) {
            out[k] = old;
            continue;
        }
        auto v = old;
        if (!options.value(k).toArray().contains(v)) {
            out[turn(k)] = v;
            continue;
        }
        if (k == "facing")
            v = turn(v);
        if (k == "orientation")
            v = turn(v.section('_', 0, 0)) + "_" + turn(v.section('_', 1, 1));
        if (k == "axis" && t == Transform::Rotate && v != "y")
            v = v == "x" ? "z" : "x";
        if (k == "rotation")
            v = QString::number(
                (t == Transform::Rotate ? v.toInt() + 4 : (t == Transform::MirrorX ? 16 : 24) - v.toInt()) %
                16);
        // Reflect whole assemblies. Vanilla's single-block mirror can leave
        // double chests reversed and inner stairs facing the wrong corner.
        if (t != Transform::Rotate && (k == "shape" || k == "hinge" || k == "type")) {
            if (v.endsWith("left"))
                v.replace("left", "right");
            else if (v.endsWith("right"))
                v.replace("right", "left");
        }
        if (k == "shape" && type.endsWith("rail")) {
            if (v.startsWith("ascending_"))
                v = "ascending_" + turn(v.mid(10));
            else if (v.contains('_')) {
                QString a = turn(v.section('_', 0, 0)), b = turn(v.section('_', 1, 1));
                if (a == "east" || a == "west")
                    std::swap(a, b);
                v = a + "_" + b;
                if (v == "south_north")
                    v = "north_south";
                if (v == "west_east")
                    v = "east_west";
            }
        }
        out[turn(k)] = v;
    }
    if (out == props)
        return id;
    // Keep imported explicit states explicit, and omit unchanged implicit defaults.
    const auto original = properties(name);
    for (auto [k, value] : props.asKeyValueRange())
        if (!original.contains(k) && out.value(k) == value)
            out.remove(k);
    return block(state(name, out));
}

Box Chunk::extent() const {
    if (!bounds.valid())
        for (int i = 0; i < 4096; i++)
            if (cells[i])
                bounds.add(local(i));
    return bounds;
}
Box World::bounds() const {
    Box b;
    for (auto &[k, c] : chunks)
        if (c->count) {
            auto e = c->extent();
            b.add(k * 16 + e.lo);
            b.add(k * 16 + e.hi);
        }
    return b;
}
const Tag *World::tile(Pos p) const {
    auto it = chunks.find(section(p));
    if (it == chunks.end())
        return nullptr;
    auto &m = it->second->tiles;
    auto t = m.find(offset(p));
    return t == m.end() ? nullptr : &t->second;
}
void World::touch(Pos k) {
    dirty.insert(k);
    for (auto n : dirs)
        dirty.insert(k + n);
}
void World::put(Pos p, Id id, const Tag *tile) {
    if (!legal(p))
        fail("Coordinates must be within ±30 million");
    Pos key = section(p);
    int i = offset(p);
    auto it = chunks.find(key);
    if (it == chunks.end() && !id)
        return;
    auto &chunk = it == chunks.end() ? chunks[key] : it->second;
    Id old = chunk ? chunk->cells[i] : 0;
    if (old == id && !tile)
        return;
    if (active)
        active->changes.try_emplace(key, chunk);
    if (!chunk) {
        if (chunks.size() > 150000) {
            chunks.erase(key);
            fail("Too many occupied sections");
        }
        chunk = std::make_shared<Chunk>();
    } else if (!chunk.unique())
        chunk = std::make_shared<Chunk>(*chunk);
    int delta = (id != 0) - (old != 0);
    chunk->count += delta;
    count += delta;
    chunk->cells[i] = id;
    chunk->bounds = {};
    if (tile && id)
        chunk->tiles[i] = *tile;
    else if (!chunk->tiles.empty())
        chunk->tiles.erase(i);
    if (active) {
        dirty.insert(key);
        for (int a = 0; a < 3; a++)
            if ((p[a] & 15) == 0 || (p[a] & 15) == 15) {
                Pos s = key;
                s[a] += (p[a] & 15) ? 1 : -1;
                dirty.insert(s);
            }
    }
    if (!chunk->count)
        chunks.erase(key);
}
void World::begin(QString label) {
    if (active)
        commit();
    active = Edit{label, {}, selection, revision, parts, intent, extensions, entities};
}
bool World::commit() {
    if (!active)
        return false;
    bool changed = !active->changes.empty() || active->parts != parts || active->intent != intent ||
                   active->entities != entities || active->extensions != extensions;
    if (changed) {
        history.push_back(std::move(*active));
        future.clear();
        revision = ++serial;
        size_t n = 0;
        for (auto &e : history)
            n += e.changes.size();
        while (history.size() > 1 && (history.size() > 160 || n > 50000)) {
            n -= history.front().changes.size();
            history.pop_front();
        }
    }
    active.reset();
    return changed;
}
void World::exchange(Edit &e) {
    for (auto &[key, other] : e.changes) {
        auto &c = chunks[key];
        count -= (c ? c->count : 0);
        std::swap(c, other);
        if (c)
            count += c->count;
        else
            chunks.erase(key);
        touch(key);
    }
    std::swap(selection, e.selection);
    parts.swap(e.parts);
    std::swap(entities, e.entities);
    std::swap(intent, e.intent);
    extensions.swap(e.extensions);
    std::swap(revision, e.rev);
}
void World::cancel() {
    if (active) {
        exchange(*active);
        active.reset();
    }
}
void World::undo(bool redo) {
    commit();
    auto &from = redo ? future : history;
    auto &to = redo ? history : future;
    if (from.empty())
        return;
    exchange(from.back());
    to.push_back(std::move(from.back()));
    from.pop_back();
}
namespace {
void shiftPart(Part &part, Pos offset) {
    part.source = {part.source.lo + offset, part.source.hi + offset};
    for (auto &p : part.copies)
        p += offset;
}
} // namespace
void Pattern::copy(const World &w, Box b, bool includeParts) {
    if (!b.valid())
        fail("Select a region to copy");
    Pattern next;
    next.size = b.size();
    next.entities = captureEntities(w, b);
    next.intent = w.intent.clipped(b, -b.lo);
    if (includeParts) {
        for (auto part : w.parts) {
            bool complete = true;
            for (int i = -1; i < part.copies.size(); ++i) {
                Box area = part.occurrence(i);
                if (!b.has(area.lo) || !b.has(area.hi)) {
                    complete = false;
                    break;
                }
            }
            if (complete) {
                shiftPart(part, -b.lo);
                next.parts.append(part);
            }
        }
    }
    w.visit(b, [&](Pos p, Id id) {
        next.blocks[p - b.lo] = id;
        if (auto t = w.tile(p))
            next.tiles[p - b.lo] = *t;
    });
    *this = std::move(next);
}
void Pattern::stamp(World &w, Pos to, bool includeAir, bool duplicate, bool includeParts) const {
    Box target(to, to + size - 1);
    if (!legal(target.lo) || !legal(target.hi))
        fail("Paste outside the project limits");
    for (const auto &[q, t] : tiles)
        checkTileMove(t);
    if (includeParts && !parts.isEmpty()) {
        auto combined = w.parts;
        QSet<QString> ids, names;
        for (const auto &part : std::as_const(combined)) {
            ids.insert(part.uid);
            names.insert(part.name.toCaseFolded());
        }
        for (auto part : parts) {
            shiftPart(part, to);
            if (!part.copies.isEmpty())
                for (int i = -1; i < part.copies.size(); ++i)
                    w.visit(part.occurrence(i), [&](Pos q, Id) {
                        if (!blocks.contains(q - to))
                            fail("Linked region contains existing scenery at " + coords(q) +
                                 ". Move it or paste without links.");
                    });
            if (ids.contains(part.uid))
                part.uid = QUuid::createUuid().toString(QUuid::WithoutBraces);
            ids.insert(part.uid);
            QString stem = part.name.left(74);
            for (int n = 2; names.contains(part.name.toCaseFolded()); ++n)
                part.name = stem + " " + QString::number(n);
            names.insert(part.name.toCaseFolded());
            combined.append(part);
        }
        validateParts(combined);
        w.parts = std::move(combined);
    }
    if (includeAir || !intent.empty()) {
        if (includeAir && target.volume() > 32000000)
            fail("Choose a smaller volume to paste air");
        QList<Pos> remove;
        w.visit(target, [&](Pos p, Id) {
            if (!blocks.contains(p - to) && (includeAir || intent.clears(p - to)))
                remove << p;
        });
        for (auto p : remove)
            w.put(p, 0);
        if (includeAir)
            w.intent.mark(target, true);
        else {
            auto placement = intent;
            placement.translate(to);
            w.intent.append(placement);
        }
    }
    for (const auto &[p, id] : blocks) {
        auto it = tiles.find(p);
        if (it == tiles.end() && w.tile(to + p))
            w.put(to + p, 0);
        w.put(to + p, id, it == tiles.end() ? nullptr : &it->second);
    }
    stampEntities(w, entities, to, duplicate);
}
Pos transformedPosition(Pos p, Pos size, Transform t) {
    if (t == Transform::Rotate)
        return {size.z - 1 - p.z, p.y, p.x};
    if (t == Transform::MirrorX)
        p.x = size.x - 1 - p.x;
    else
        p.z = size.z - 1 - p.z;
    return p;
}
void Pattern::transform(Transform t) {
    World assembly;
    assembly.parts = parts;
    transformParts(assembly, Box({}, size - 1), t);
    Tag objects = entities;
    transformEntities(objects, size, t);
    auto coverage = intent;
    coverage.transform(size, t);
    Map<Id> result;
    Map<Tag> data;
    QHash<Id, Id> states;
    for (auto &[p, id] : blocks) {
        Pos q = transformedPosition(p, size, t);
        if (!states.contains(id))
            states[id] = transformState(id, t);
        result[q] = states.value(id);
        if (auto it = tiles.find(p); it != tiles.end())
            data[q] = transformedTile(it->second, t);
    }
    parts.swap(assembly.parts);
    entities = std::move(objects);
    intent = std::move(coverage);
    blocks.swap(result);
    tiles.swap(data);
    if (t == Transform::Rotate)
        std::swap(size.x, size.z);
}
void line(Pos a, Pos b, const std::function<void(Pos)> &fn) {
    auto d = glm::abs(a - b);
    int n = std::max({d.x, d.y, d.z, 1});
    if (n > 2000000)
        fail("Line exceeds two million blocks");
    for (int i = 0; i <= n; ++i)
        fn(a + Pos(glm::round(glm::dvec3(b - a) * (double(i) / n))));
}
void shape(Box b, Tool tool, bool hollow, const std::function<void(Pos)> &fn, int axis) {
    if (b.volume() > 32000000)
        fail("Edit at most 32 million cells at once");
    auto inside = [&](Pos p) {
        if (!b.has(p))
            return false;
        if (tool == Tool::Box)
            return true;
        auto d = (glm::dvec3(p - b.lo) * 2.0 + 1.0) / glm::dvec3(b.size()) - 1.0;
        if (tool == Tool::Cylinder)
            d[axis] = 0;
        return glm::dot(d, d) <= 1.000001;
    };
    b.each([&](Pos p) {
        if (!inside(p))
            return;
        if (hollow) {
            for (Pos dir : dirs)
                if (!inside(p + dir)) {
                    fn(p);
                    break;
                }
        } else
            fn(p);
    });
}
void flood(World &w, Pos start, Id id) {
    auto old = w.get(start);
    if (old == id || !old)
        return;
    std::vector<Pos> todo{start};
    auto replace = [&](Pos p) {
        auto tile = compatibleTile(old, id, w.tile(p));
        w.put(p, id, tile ? &*tile : nullptr);
    };
    replace(start);
    while (!todo.empty()) {
        auto p = todo.back();
        todo.pop_back();
        for (auto d : dirs) {
            auto q = p + d;
            if (w.get(q) == old && (!w.selection || w.selection->has(q))) {
                replace(q);
                todo.push_back(q);
            }
        }
    }
}
