#pragma once
#include "nbt.h"
#include <glm/glm.hpp>
#include <unordered_map>
#include <unordered_set>
#include <deque>
using Pos = glm::ivec3;
using Id = quint16;
struct PosHash {
    size_t operator()(Pos v) const noexcept {
        return (unsigned(v.x) * 73856093u) ^ (unsigned(v.y) * 19349663u) ^ (unsigned(v.z) * 83492791u);
    }
};
template <class T> using Map = std::unordered_map<Pos, T, PosHash>;
using Set = std::unordered_set<Pos, PosHash>;
inline const Pos dirs[] = {{1, 0, 0}, {-1, 0, 0}, {0, 1, 0}, {0, -1, 0}, {0, 0, 1}, {0, 0, -1}};
inline Pos section(Pos p) {
    return p >> 4;
}
inline int offset(Pos p) {
    return (p.x & 15) | ((p.z & 15) << 4) | ((p.y & 15) << 8);
}
inline Pos local(int i) {
    return {i & 15, i >> 8, (i >> 4) & 15};
}
inline QString coords(Pos p, QString sep = "  ") {
    return QString::number(p.x) + sep + QString::number(p.y) + sep + QString::number(p.z);
}
inline QString dims(Pos p) {
    return coords(p, " × ");
}
inline bool legal(Pos p) {
    return glm::all(glm::lessThanEqual(p, Pos(30000000))) &&
           glm::all(glm::greaterThanEqual(p, Pos(-30000000)));
}
struct Box {
    Pos lo{30000001}, hi{-30000001};
    Box() = default;
    Box(Pos p, Pos q) : lo(glm::min(p, q)), hi(glm::max(p, q)) {}
    bool operator==(const Box &) const = default;
    void add(Pos p) {
        lo = glm::min(lo, p);
        hi = glm::max(hi, p);
    }
    bool valid() const { return glm::all(glm::lessThanEqual(lo, hi)); }
    bool has(Pos p) const {
        return glm::all(glm::greaterThanEqual(p, lo)) && glm::all(glm::lessThanEqual(p, hi));
    }
    bool intersects(Box b) const {
        return glm::all(glm::lessThanEqual(lo, b.hi)) && glm::all(glm::greaterThanEqual(hi, b.lo));
    }
    Pos size() const { return valid() ? hi - lo + 1 : Pos(0); }
    double volume() const {
        auto s = size();
        return double(s.x) * s.y * s.z;
    }
    template <class Fn> void each(Fn fn) const {
        for (int y = lo.y; y <= hi.y; y++)
            for (int z = lo.z; z <= hi.z; z++)
                for (int x = lo.x; x <= hi.x; x++)
                    fn(Pos{x, y, z});
    }
};
using Props = QMap<QString, QString>;
QString base(QString name);
Props properties(QString name);
QString state(QString name, Props props);
Id block(QString name);
const QString &nameOf(Id id);
int stateCount();
const QJsonObject &blockRegistry();
QJsonObject stateOptions(Id id);
Props stateDefaults(Id id);
Id resolvedState(Id id);
Id replaceState(Id from, Id to);
enum class Transform { Rotate, MirrorX, MirrorZ };
#include "intent.h"
Id transformState(Id id, Transform t);
Pos transformedPosition(Pos p, Pos size, Transform t);
struct Chunk {
    Id cells[4096]{};
    int count = 0;
    std::map<int, Tag> tiles;
    mutable Box bounds;
    Box extent() const;
};
using ChunkPtr = std::shared_ptr<Chunk>;
using Chunks = Map<ChunkPtr>;
// Native project metadata. The blocks in every occurrence are real, independently
// exportable cells. Refresh is explicit so a draft cannot silently affect a copy.
struct Part {
    QString name;
    Box source;
    QList<Pos> copies;
    QString uid = QUuid::createUuid().toString(QUuid::WithoutBraces);
    // Local pivot in half-cell units. An unset pivot follows the center when resized.
    std::optional<Pos> pivotTwice = {};
    int basis = 0;
    QMap<int, int> orientations = {};     // Relative to source, identity omitted
    QMap<int, QList<Box>> overrides = {}; // Local regions protected from refresh
    QMap<int, QString> copyIds = {};      // Stable anchors for comments on individual instances
    Pos pivot() const { return pivotTwice.value_or(source.size() - 1); }
    Box occurrence(int index) const {
        if (index < 0)
            return source;
        Pos size = source.size();
        if (orientations.value(index) & 1)
            std::swap(size.x, size.z);
        return Box(copies.at(index), copies.at(index) + size - 1);
    }
    void detach(int index);
    bool operator==(const Part &) const = default;
};
struct Edit {
    QString name;
    Chunks changes;
    std::optional<Box> selection;
    qint64 rev;
    QList<Part> parts;
    PlacementIntent intent;
    QMap<QString, Tag> extensions;
    Tag entities = Tag::array();
    std::optional<Box> transferred = {};
    bool allowDetailChange = false;
};
struct World {
    QString title = "Untitled", author, description;
    int dataVersion = 5023;
    Chunks chunks;
    Tag entities = Tag::array();
    qint64 count = 0;
    Set dirty;
    std::optional<Box> selection;
    QList<Part> parts;
    PlacementIntent intent;
    QMap<QString, Tag> extensions;
    std::deque<Edit> history, future;
    std::optional<Edit> active;
    qint64 revision = 0, serial = 0;
    Id get(Pos p) const {
        auto it = chunks.find(section(p));
        return it == chunks.end() ? 0 : it->second->cells[offset(p)];
    }
    const Tag *tile(Pos p) const;
    void put(Pos p, Id id, const Tag *tile = nullptr);
    void begin(QString label);
    bool commit();
    void cancel();
    void undo(bool redo = false);
    void exchange(Edit &e);
    void touch(Pos section);
    Box bounds() const;
    template <class Fn> void visit(Box box, Fn fn) const {
        for (auto &[key, chunk] : chunks) {
            Pos p = key * 16;
            if (!box.intersects({p, p + 15}))
                continue;
            for (int i = 0; i < 4096; i++)
                if (auto id = chunk->cells[i]) {
                    Pos v = p + local(i);
                    if (box.has(v))
                        fn(v, id);
                }
        }
    }
};
struct Pattern {
    Pos size{};
    Map<Id> blocks;
    Map<Tag> tiles;
    Tag entities = Tag::array();
    PlacementIntent intent;
    QList<Part> parts;
    bool empty() const { return blocks.empty() && intent.empty() && entities.list.empty() && parts.empty(); }
    void copy(const World &w, Box b, bool includeParts = false);
    void stamp(World &w, Pos to, bool includeAir = false, bool duplicate = true,
               bool includeParts = true) const;
    void transform(Transform t);
};
enum class Tool { Select, Hand, Build, Erase, Paint, Pick, Fill, Line, Box, Cylinder, Sphere, Paste, Detail };
void line(Pos a, Pos b, const std::function<void(Pos)> &fn);
void shape(Box b, Tool tool, bool hollow, const std::function<void(Pos)> &fn, int axis = 1);
void flood(World &w, Pos start, Id id);
World sample();
World viaduct();
World loadFile(QString path, QByteArray *inputDigest = nullptr);
World loadBuildBytes(const QByteArray &data);
QByteArray buildBytes(const World &w, const QString &ext, Box area, QImage preview = {});
QByteArray projectBytes(const World &w);
World loadProjectBytes(const QByteArray &bytes);
void writeFile(const World &w, QString path, Box area, QImage preview = {});
