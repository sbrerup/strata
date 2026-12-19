#include "world.h"
#include "parts.h"
#include "details.h"
#include <QtEndian>
#include <bit>
namespace {
constexpr quint32 magic = 182827830;
constexpr qsizetype maxFileBytes = 512 * 1024 * 1024;
constexpr int maxLitematicCells = 600000000;
enum class PaletteMode { Native, Litematic, Blueprint, LegacyBlueprint };
Tag vec(Pos p) {
    Tag t;
    t["x"] = p.x;
    t["y"] = p.y;
    t["z"] = p.z;
    return t;
}
Pos pos(const Tag &t) {
    return {t.value("x"), t.value("y"), t.value("z")};
}
Tag withPos(Tag t, Pos p) {
    t["x"] = p.x;
    t["y"] = p.y;
    t["z"] = p.z;
    return t;
}
Tag entitiesIn(const World &w, Box area) {
    Tag result = Tag::array();
    for (const auto &entity : w.entities.list) {
        if (!entityCell(entity))
            fail("An entity has no usable position. Save as .strata to keep the original object data.");
        if (entityInside(entity, area)) {
            auto copy = entity;
            if (copy.at("pos").type && !copy.at("Pos").type) {
                copy["Pos"] = copy.at("pos");
                copy.fields.erase("pos");
            }
            if (copy.at("Pos").element != 6 || copy.at("Pos").list.size() != 3)
                fail("An entity lacks a precise position. Save as .strata to retain its data.");
            result.list.push_back(std::move(copy));
        }
    }
    return result;
}
Tag entry(Id id) {
    Tag t;
    t["Name"] = base(nameOf(id));
    auto p = properties(nameOf(id));
    for (auto [k, v] : p.asKeyValueRange())
        t["Properties"][k] = v;
    return t;
}
Id unpackEntry(const Tag &t) {
    if (t.type == 8) {
        Tag v;
        v["Name"] = t.str;
        return unpackEntry(v);
    }
    if (t.at("").type == 8)
        return unpackEntry(t.at(""));
    QString n = t.text("Name");
    if (n.isEmpty())
        n = t.text("id");
    if (n.isEmpty())
        fail("Missing block name");
    Props props;
    for (auto &[k, v] : (t.at("Properties").type ? t.at("Properties") : t.at("properties")).fields)
        props[k] = v.str;
    return block(state(n, props));
}
// Litematica uses a continuous bit stream. Axiom uses Minecraft's padded chunks.
struct Packed {
    int bits, per;
    bool padded;
    quint64 mask;
    Packed(size_t n, bool pad)
        : bits(std::max(pad ? 4 : 2, int(std::bit_width(n - 1)))), per(64 / bits), padded(pad),
          mask((1ULL << bits) - 1) {}
    size_t words(size_t n) const { return padded ? (n + per - 1) / per : (n * bits + 63) / 64; }
    size_t bit(size_t i) const { return padded ? (i / per) * 64 + (i % per) * bits : i * bits; }
    void put(std::vector<quint64> &a, size_t i, quint64 v) const {
        auto b = bit(i), j = b / 64, s = b % 64;
        a[j] |= v << s;
        if (s + bits > 64)
            a[j + 1] |= v >> (64 - s);
    }
    int get(const std::vector<quint64> &a, size_t i) const {
        auto b = bit(i), j = b / 64, s = b % 64;
        auto v = a[j] >> s;
        if (s + bits > 64)
            v |= a[j + 1] << (64 - s);
        return v & mask;
    }
};
void readVolume(World &w, const Tag &palette, const Tag &data, Pos origin, Pos size, PaletteMode mode,
                const QString &name = {}) {
    auto n = palette.list.size();
    if (!n || n > 65536)
        fail("Invalid block palette");
    bool lite = mode == PaletteMode::Litematic, native = mode == PaletteMode::Native;
    // Axiom changed its empty sentinel in v2. Air itself is a request to
    // remove a block. In Litematica, structure void skips a cell on paste.
    auto skip = mode == PaletteMode::Blueprint ? "minecraft:void_air" : "minecraft:structure_void";
    struct Cell {
        Id id;
        bool skip;
    };
    std::vector<Cell> ids;
    for (const auto &t : palette.list) {
        auto id = unpackEntry(t);
        const auto key = base(nameOf(id));
        if (!native && (key == "minecraft:cave_air" || key == "minecraft:void_air"))
            id = 0;
        ids.push_back({id, !native && key == skip});
    }
    Packed pack(n, !lite);
    Box area(origin, origin + size - 1);
    size_t count = size_t(area.volume());
    if (n > 1 && data.longs.size() < pack.words(count))
        fail("Missing packed blocks");
    if (n == 1 && (ids[0].skip || !ids[0].id)) {
        if (!native && !ids[0].skip)
            w.intent.regions.append({name, area});
        return;
    }
    QBitArray mask;
    Box clears;
    size_t i = 0;
    for (int y = 0; y < size.y; y++)
        for (int z = 0; z < size.z; z++)
            for (int x = 0; x < size.x; x++, i++) {
                auto v = n == 1 ? 0 : pack.get(data.longs, i);
                if (size_t(v) >= n)
                    fail("Missing palette entry");
                Pos p = origin + Pos(x, y, z);
                auto cell = ids[v];
                if (cell.skip) {
                    if (lite) {
                        if (mask.isEmpty())
                            mask.fill(true, count);
                        mask.clearBit(i);
                    }
                } else if (cell.id)
                    w.put(p, cell.id);
                else if (!lite && !native) {
                    if (mask.isEmpty())
                        mask.resize(count);
                    mask.setBit(i);
                    clears.add(p);
                }
            }
    if (lite && (mask.isEmpty() || mask.count(true)))
        w.intent.regions.append({name, area, mask});
    else if (clears.valid()) {
        // Tight margins matter when this blueprint becomes a clipboard.
        PlacementIntent section;
        section.regions.append({{}, area, mask});
        w.intent.append(section.clipped(clears));
    }
}
void readExtras(World &w, const Tag &t, Pos origin, Pos anchor, QString key) {
    for (auto &tile : t.at(key).list) {
        auto p = origin + pos(tile);
        if (w.get(p))
            w.put(p, w.get(p), &tile);
    }
    for (auto &e : t.at("Entities").list)
        w.entities.list.push_back(shiftedEntity(e, anchor));
}
void readLitematic(World &w, const Tag &root) {
    auto &meta = root.at("Metadata");
    w.title = meta.text("Name");
    w.author = meta.text("Author");
    w.description = meta.text("Description");
    w.dataVersion = root.value("MinecraftDataVersion", w.dataVersion);
    auto &regions = root.at("Regions").fields;
    if (regions.empty())
        fail("No Litematica regions");
    double total = 0;
    for (auto &[name, r] : regions) {
        Pos anchor = pos(r.at("Position")), size = pos(r.at("Size"));
        if (!legal(anchor) || !legal(size) || glm::any(glm::equal(size, Pos(0))))
            fail("Invalid region dimensions");
        Pos origin = anchor + glm::min(size + 1, Pos(0));
        size = glm::abs(size);
        if (!legal(origin) || !legal(origin + size - 1))
            fail("Region extends outside project limits");
        total += double(size.x) * size.y * size.z;
        if (total > maxLitematicCells)
            fail("Combined region volume exceeds 600 million");
        readVolume(w, r.at("BlockStatePalette"), r.at("BlockStates"), origin, size, PaletteMode::Litematic,
                   name);
        readExtras(w, r, origin, anchor, "TileEntities");
        for (auto k : {"PendingBlockTicks", "PendingFluidTicks"})
            if (!r.at(k).list.empty())
                w.extensions["ImportWarnings"]["ScheduledUpdates"] = 1;
    }
}
void readChunks(World &w, const Tag &body, const Tag &header, bool native) {
    w.title = header.text("Name");
    w.author = header.text("Author");
    w.description = header.text("Description");
    w.dataVersion = body.value("DataVersion", w.dataVersion);
    if (native) {
        const auto &parts = header.at("Parts").list;
        if (parts.size() > 1024)
            fail("Too many named parts");
        auto corner = [](const Tag &tag) {
            for (auto k : {"x", "y", "z"})
                if (tag.at(k).type != 3)
                    fail("Missing part coordinate");
            return pos(tag);
        };
        for (const auto &entry : parts) {
            Part part{entry.text("Name"), {corner(entry.at("Min")), corner(entry.at("Max"))}, {}};
            const auto &copies = entry.at("Copies").list;
            if (copies.size() > 1024)
                fail("Too many linked copies");
            for (const auto &c : copies)
                part.copies.append(corner(c));
            readPartFields(entry, part);
            w.parts.append(std::move(part));
        }
        validateParts(w.parts);
        for (const auto &[name, data] : header.at("Extensions").fields)
            w.extensions.insert(name, data);
        const auto &intent = header.at("Placement");
        if (intent.type && intent.type != 9)
            fail("Invalid placement region list");
        for (const auto &t : intent.list) {
            IntentRegion r{t.text("Name"), {corner(t.at("Min")), corner(t.at("Max"))}};
            if (!legal(r.area.lo) || !legal(r.area.hi) || r.area.volume() > maxLitematicCells)
                fail("Invalid placement region bounds");
            if (const auto &mask = t.at("Mask"); mask.type) {
                auto len = qsizetype(r.area.volume());
                if (mask.type != 7 || mask.bytes.size() != (len + 7) / 8)
                    fail("Invalid placement mask");
                r.mask = QBitArray::fromBits(mask.bytes.constData(), len);
            }
            w.intent.regions.append(std::move(r));
        }
    }
    auto &parts = body.at("BlockRegion");
    if (parts.type != 9)
        fail("Missing section list");
    auto mode = native                           ? PaletteMode::Native
                : header.value("Version", 1) < 2 ? PaletteMode::LegacyBlueprint
                                                 : PaletteMode::Blueprint;
    for (auto &c : parts.list) {
        Pos k(c.value("X"), c.value("Y"), c.value("Z"));
        if (glm::any(glm::greaterThan(k, Pos(1875000))) || glm::any(glm::lessThan(k, Pos(-1875000))))
            fail("Invalid section coordinate");
        auto &bs = c.at("BlockStates");
        readVolume(w, bs.at("palette"), bs.at("data"), k * 16, Pos(16), mode);
    }
    readExtras(w, body, {}, {}, "BlockEntities");
}
struct Palette {
    QHash<Id, int> index;
    Tag tags = Tag::array();
    Palette(bool bp) { add(bp ? block("void_air") : 0); }
    void add(Id id) {
        if (!index.contains(id)) {
            if (tags.list.size() >= 65536)
                fail("Too many block states in one region");
            index[id] = tags.list.size();
            tags.list.push_back(entry(id));
        }
    }
};
Tag meta(const World &w) {
    Tag t;
    t["Name"] = w.title;
    t["Author"] = w.author;
    t["Description"] = w.description;
    return t;
}
Tag chunks(const World &w, Box area, bool native) {
    Tag root;
    root["DataVersion"] = w.dataVersion;
    if (native) {
        // A 1.0 editor must refuse projects whose metadata it would silently discard.
        root["StrataVersion"] = w.parts.empty() && w.intent.empty() && w.extensions.empty() ? 1 : 3;
        root["Project"] = meta(w);
        validateParts(w.parts);
        auto &parts = root["Project"]["Parts"] = Tag::array();
        for (const auto &part : w.parts) {
            Tag entry;
            entry["Name"] = part.name;
            entry["Min"] = vec(part.source.lo);
            entry["Max"] = vec(part.source.hi);
            auto &copies = entry["Copies"] = Tag::array();
            for (auto p : part.copies)
                copies.list.push_back(vec(p));
            writePartFields(entry, part);
            parts.list.push_back(std::move(entry));
        }
        for (auto [name, data] : w.extensions.asKeyValueRange())
            root["Project"]["Extensions"][name] = data;
        if (!w.intent.empty()) {
            auto &regions = root["Project"]["Placement"] = Tag::array();
            for (const auto &r : w.intent.regions) {
                if (!r.area.valid() || !legal(r.area.lo) || !legal(r.area.hi) ||
                    r.area.volume() > maxLitematicCells)
                    fail("Invalid placement region bounds");
                Tag t;
                t["Name"] = r.name;
                t["Min"] = vec(r.area.lo);
                t["Max"] = vec(r.area.hi);
                if (!r.mask.isEmpty()) {
                    if (r.mask.size() != qsizetype(r.area.volume()))
                        fail("Invalid placement mask");
                    auto &mask = t["Mask"] = Tag::scalar(7);
                    mask.bytes = QByteArray(r.mask.bits(), (r.mask.size() + 7) / 8);
                }
                regions.list.push_back(std::move(t));
            }
        }
    }
    auto &parts = root["BlockRegion"] = Tag::array();
    auto &tiles = root["BlockEntities"] = Tag::array();
    auto coverage = native ? Map<QBitArray>() : coverageSections(w.intent, area);
    const Id skip = native ? 0 : block("void_air");
    auto emitSection = [&](Pos k, const Chunk *c, const QBitArray *clear) {
        Pos p = k * 16;
        Palette palette(!native);
        auto cell = [&](int i) -> std::optional<Id> {
            if (c && c->cells[i] && area.has(p + local(i)))
                return c->cells[i];
            if (clear && clear->testBit(i))
                return Id(0);
            return {};
        };
        for (int i = 0; i < 4096; ++i)
            if (auto id = cell(i)) {
                if (!native && *id == skip)
                    fail(
                        "Axiom uses void_air to skip cells. Remove that technical state or save as .strata.");
                palette.add(*id);
            }
        if (palette.index.size() == 1)
            return;
        if (!native && (k.y < -2048 || k.y > 2047))
            fail(
                "This height exceeds Axiom’s section range. Move the build closer to Y=0 or use .litematic.");
        if (native && root.value("StrataVersion") == 1)
            for (const auto &item : palette.tags.list)
                if (item.text("Name") == "minecraft:void_air" || item.text("Name") == "minecraft:cave_air") {
                    root["StrataVersion"] = 2;
                    break;
                }
        Tag part;
        part["X"] = k.x;
        part["Y"] = k.y;
        part["Z"] = k.z;
        // Include both the legacy palette keys and the newer Java block-state codec keys.
        if (!native)
            for (auto &item : palette.tags.list) {
                item["id"] = item.at("Name");
                if (item.at("Properties").type)
                    item["properties"] = item.at("Properties");
            }
        Packed packing(palette.index.size(), true);
        auto &bs = part["BlockStates"];
        bs["palette"] = std::move(palette.tags);
        auto &data = bs["data"] = Tag::scalar(12);
        data.longs.resize(packing.words(4096));
        for (int i = 0; i < 4096; ++i)
            if (auto id = cell(i))
                packing.put(data.longs, i, palette.index.value(*id));
        if (c)
            for (auto &[i, t] : c->tiles)
                if (area.has(p + local(i)))
                    tiles.list.push_back(withPos(t, p + local(i)));
        parts.list.push_back(std::move(part));
    };
    for (const auto &[k, c] : w.chunks) {
        if (!area.intersects({k * 16, k * 16 + 15}))
            continue;
        auto found = coverage.find(k);
        emitSection(k, c.get(), found == coverage.end() ? nullptr : &found->second);
    }
    for (const auto &[k, bits] : coverage)
        if (!w.chunks.contains(k))
            emitSection(k, nullptr, &bits);
    root["Entities"] = native ? w.entities : entitiesIn(w, area);
    return root;
}
// Merge neighboring occupied runs into solid boxes. A single enclosing
// box would turn the road between two columns into destructive air.
void joinRuns(std::vector<Box> &runs, int axis) {
    auto key = [a = (axis + 1) % 3, b = (axis + 2) % 3](const Box &r) {
        return std::array{r.lo[a], r.hi[a], r.lo[b], r.hi[b]};
    };
    std::sort(runs.begin(), runs.end(), [&](const Box &a, const Box &b) {
        return key(a) == key(b) ? a.lo[axis] < b.lo[axis] : key(a) < key(b);
    });
    size_t n = 0;
    for (const auto &box : runs) {
        if (n && key(runs[n - 1]) == key(box) && runs[n - 1].hi[axis] + 1 == box.lo[axis])
            runs[n - 1].hi[axis] = box.hi[axis];
        else
            runs[n++] = box;
    }
    runs.resize(n);
}

QList<IntentRegion> exportRegions(const World &w, Box area) {
    if (w.intent.empty() && w.count && area.volume() == w.count && area == w.bounds())
        return {{{}, area}};
    QList<IntentRegion> regions;
    PlacementIntent sparse;
    // Two pasted source regions can overlap. Assign every cell to at most
    // one delivery region, even if the second paste cleared an earlier block.
    // Preserve disjoint named footprints and pack the uncovered remainder.
    Map<QList<int>> owners;
    const auto clipped = w.intent.clipped(area);
    for (const auto &r : clipped.regions) {
        if (r.name.isEmpty() && !r.mask.isEmpty()) {
            sparse.regions.append(r);
            continue;
        }
        Box keys(section(r.area.lo), section(r.area.hi));
        if (keys.volume() > 150001)
            fail("Placement spans too many sections. Export a smaller selection.");
        bool intersects = false;
        keys.each([&](Pos k) {
            if (intersects)
                return;
            auto at = owners.find(k);
            if (at != owners.end())
                for (int index : at->second)
                    if (regions.at(index).area.intersects(r.area)) {
                        intersects = true;
                        break;
                    }
        });
        if (intersects) {
            sparse.regions.append(r);
            continue;
        }
        int index = regions.size();
        keys.each([&](Pos k) { owners[k] << index; });
        regions.append(r);
    }
    auto remaining = coverageSections(sparse, area);
    for (const auto &[k, c] : w.chunks) {
        if (!area.intersects({k * 16, k * 16 + 15}))
            continue;
        auto &bits = remaining[k];
        bits.resize(4096);
        for (int i = 0; i < 4096; ++i)
            if (c->cells[i] && area.has(k * 16 + local(i)))
                bits.setBit(i);
    }
    // Preserve each supplied region and only generate boxes for extra cells.
    for (const auto &r : regions) {
        Box keys(section(r.area.lo), section(r.area.hi));
        auto exclude = [&](Pos k, QBitArray &bits) {
            Box part(glm::max(r.area.lo, k * 16), glm::min(r.area.hi, k * 16 + 15));
            part.each([&](Pos p) {
                if (r.covers(p) || w.get(p))
                    bits.clearBit(offset(p));
            });
        };
        if (keys.volume() < remaining.size())
            keys.each([&](Pos k) {
                if (auto it = remaining.find(k); it != remaining.end())
                    exclude(k, it->second);
            });
        else
            for (auto &[k, bits] : remaining)
                if (keys.has(k))
                    exclude(k, bits);
    }

    std::vector<Box> runs;
    const auto tooMany = "Too many separate regions to export without clearing gaps. "
                         "Use an Axiom .bp blueprint or select a smaller area.";
    for (const auto &[k, bits] : remaining) {
        if (bits.count(true) == 4096)
            runs.emplace_back(k * 16, k * 16 + 15);
        else
            for (int i = 0; i < 4096; ++i)
                if (bits.testBit(i)) {
                    Pos first = k * 16 + local(i);
                    while ((i & 15) != 15 && bits.testBit(i + 1))
                        ++i;
                    runs.emplace_back(first, k * 16 + local(i));
                }
        if (runs.size() > 2000000)
            fail(tooMany);
    }
    for (int axis : {0, 2, 1})
        joinRuns(runs, axis);
    if (runs.size() + regions.size() > 65536)
        fail(tooMany);
    for (const auto &b : runs)
        regions.append({{}, b});
    return regions;
}

Tag litematic(const World &w, Box area) {
    Tag root;
    root["Version"] = 7;
    root["SubVersion"] = 1;
    root["MinecraftDataVersion"] = w.dataVersion;
    Tag m = meta(w);
    auto time = Tag::scalar(4, QDateTime::currentMSecsSinceEpoch());
    m["TimeCreated"] = time;
    m["TimeModified"] = time;
    auto &regions = root["Regions"];
    auto plan = exportRegions(w, area);
    auto contents = entitiesIn(w, area);
    if (plan.empty()) {
        if (contents.list.empty())
            fail("No blocks, clear cells or objects in this export.");
        // Litematica requires a parent region even for a single stand.
        // Its placement path skips structure void unconditionally.
        auto anchor = *entityCell(contents.list.front());
        plan.append(IntentRegion{w.title, Box(anchor, anchor), QBitArray(1, false)});
    }
    Box enclosing;
    int total = 0, volume = 0;
    QHash<QString, int> serial;
    const auto skip = block("structure_void");
    for (const auto &region : plan) {
        Box b = region.area;
        enclosing.add(b.lo);
        enclosing.add(b.hi);
        if (!legal(b.size()) || b.volume() > maxLitematicCells - volume)
            fail("Litematica region limits exceeded. Export a smaller selection.");
        volume += int(b.volume());
        Palette palette(false);
        Tag r;
        auto &tiles = r["TileEntities"] = Tag::array();
        auto visit = [&](auto fn) {
            if (region.mask.isEmpty() && b.volume() > w.chunks.size() * 1024.)
                w.visit(b, fn);
            else
                b.each([&](Pos p) {
                    if (auto id = w.get(p))
                        fn(p, id);
                    else if (!region.covers(p))
                        fn(p, skip);
                });
        };
        visit([&](Pos p, Id id) {
            if (id == skip && w.get(p))
                fail("Litematica skips structure void. Remove that block or export an Axiom .bp instead.");
            if (id != skip)
                ++total;
            palette.add(id);
            if (auto t = w.tile(p))
                tiles.list.push_back(withPos(*t, p - b.lo));
        });
        Packed packing(palette.index.size(), false);
        auto &data = r["BlockStates"] = Tag::scalar(12);
        data.longs.resize(packing.words(b.volume()));
        Pos s = b.size();
        visit([&](Pos p, Id id) {
            Pos q = p - b.lo;
            size_t i = (size_t(q.y) * s.z + q.z) * s.x + q.x;
            packing.put(data.longs, i, palette.index.value(id));
        });
        r["BlockStatePalette"] = std::move(palette.tags);
        r["Position"] = vec(b.lo);
        r["Size"] = vec(s);
        r["PendingBlockTicks"] = Tag::array();
        r["PendingFluidTicks"] = Tag::array();
        auto &entities = r["Entities"] = Tag::array();
        // Keep entities relative to their containing region. Objects outside
        // all boxes (e.g. a stand above a floor) still need an anchor.
        std::erase_if(contents.list, [&](const Tag &e) {
            if (&region != &plan.back() && !entityInside(e, b))
                return false;
            entities.list.push_back(shiftedEntity(e, -b.lo));
            return true;
        });
        auto name = region.name.isEmpty() ? w.title : region.name;
        auto unique = name;
        while (regions.fields.contains(unique))
            unique = name + " " + QString::number(++serial[name] + 1);
        regions[unique] = std::move(r);
    }
    m["EnclosingSize"] = vec(enclosing.size());
    m["RegionCount"] = int(regions.fields.size());
    m["TotalBlocks"] = total;
    m["TotalVolume"] = volume;
    root["Metadata"] = std::move(m);
    return root;
}

World readProject(const Tag &root) {
    int version = root.value("StrataVersion");
    if (version < 1 || version > 3)
        fail("Unsupported Strata project version. Open it with a compatible version of Strata.");
    World w;
    readChunks(w, root, root.at("Project"), true);
    return w;
}
} // namespace

QByteArray projectBytes(const World &w) {
    return gzipData(encode(chunks(w, w.bounds(), true)), true);
}

World loadProjectBytes(const QByteArray &bytes) {
    if (bytes.size() > maxFileBytes)
        fail("File exceeds 512 MiB");
    return readProject(decode(bytes.startsWith(char(10)) ? bytes : gzipData(bytes, false)));
}

World loadFile(QString path, QByteArray *inputDigest) {
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        fail(file.errorString());
    const auto size = file.size();
    if (size > maxFileBytes)
        fail("File exceeds 512 MiB");
    auto data = file.read(size + 1);
    if (file.error() != QFileDevice::NoError)
        fail(file.errorString());
    if (data.size() != size)
        fail("The input changed while it was being read. Try again.");
    // Review receipts must identify the bytes parsed below, even if a caller
    // replaces the source on disk while this project is being inspected.
    if (inputDigest)
        *inputDigest = QCryptographicHash::hash(data, QCryptographicHash::Sha256);
    auto w = loadBuildBytes(data);
    if (w.title.trimmed().isEmpty())
        w.title = QFileInfo(path).completeBaseName();
    return w;
}
World loadBuildBytes(const QByteArray &data) {
    if (data.size() > maxFileBytes)
        fail("File exceeds 512 MiB");
    World w;
    if (data.size() >= 4 && qFromBigEndian<quint32>(data.constData()) == magic) {
        qsizetype i = 4;
        auto part = [&] {
            if (i + 4 > data.size())
                fail("Missing blueprint section");
            auto len = qFromBigEndian<quint32>(data.constData() + i);
            i += 4;
            if (len > data.size() - i)
                fail("Truncated blueprint");
            i += len;
            return data.sliced(i - len, len);
        };
        auto header = decode(part());
        part();
        auto body = decode(gzipData(part(), false));
        readChunks(w, body, header, false);
    } else {
        auto root = decode(data.startsWith(char(10)) ? data : gzipData(data, false));
        if (root.at("StrataVersion").type)
            w = readProject(root);
        else
            readLitematic(w, root);
    }
    return w;
}
QByteArray buildBytes(const World &w, const QString &ext, Box area, QImage preview) {
    QByteArray data;
    if (ext == "strata")
        data = projectBytes(w);
    else if (ext == "litematic") {
        auto root = litematic(w, area);
        if (!preview.isNull()) {
            auto image = preview.scaled(140, 140, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
            image = image.copy((image.width() - 140) / 2, (image.height() - 140) / 2, 140, 140)
                        .convertToFormat(QImage::Format_ARGB32);
            auto &pixels = root["Metadata"]["PreviewImageData"] = Tag::scalar(11);
            pixels.bytes.resize(140 * 140 * 4);
            qToBigEndian<quint32>(image.constBits(), 140 * 140, pixels.bytes.data());
        }
        data = gzipData(encode(root), true);
    } else if (ext == "bp") {
        int count = 0;
        w.visit(area, [&](Pos, Id) { count++; });
        bool clear = clearCount(w, area) > 0;
        if (!count && !clear && entitiesIn(w, area).list.empty())
            fail("No blocks, clear cells or objects in this export.");
        Tag h = meta(w);
        h["Version"] = Tag::scalar(4, 2);
        h["Tags"] = Tag::array(8);
        h["ThumbnailYaw"] = Tag::real(135);
        h["ThumbnailPitch"] = Tag::real(30);
        h["LockedThumbnail"] = Tag::scalar(1);
        h["BlockCount"] = count;
        h["ContainsAir"] = Tag::scalar(1, clear);
        if (preview.isNull()) {
            preview = QImage(96, 96, QImage::Format_ARGB32);
            preview.fill(Qt::transparent);
        }
        auto image = preview.scaled(96, 96, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
        QByteArray png;
        QBuffer buf(&png);
        buf.open(QIODevice::WriteOnly);
        image.copy((image.width() - 96) / 2, (image.height() - 96) / 2, 96, 96).save(&buf, "PNG");
        QDataStream out(&data, QIODevice::WriteOnly);
        out << magic;
        for (auto &b : {encode(h), png, gzipData(encode(chunks(w, area, false)), true)}) {
            out << quint32(b.size());
            out.writeRawData(b.data(), b.size());
        }
    } else
        fail("Choose .strata, .bp or .litematic");
    if (data.size() > maxFileBytes)
        fail("File exceeds 512 MiB");
    return data;
}
void writeFile(const World &w, QString path, Box area, QImage preview) {
    const auto data = buildBytes(w, QFileInfo(path).suffix().toLower(), area, std::move(preview));
    QSaveFile file(path);
    if (!file.open(QIODevice::WriteOnly) || file.write(data) != data.size() || !file.commit())
        fail(file.errorString());
}
