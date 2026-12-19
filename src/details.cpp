#include "details.h"
#include <QtEndian>
#include <bit>
#include <cmath>

int storageCapacity(QString name) {
    if (name == "chest" || name == "trapped_chest" || name.endsWith("copper_chest") || name == "barrel" ||
        name.endsWith("shulker_box"))
        return 27;
    if (name == "dropper" || name == "dispenser")
        return 9;
    if (name == "hopper")
        return 5;
    return 0;
}
QString editableTileType(Id id) {
    auto s = base(nameOf(id));
    if (!s.startsWith("minecraft:") || !blockRegistry().contains(s.mid(10)))
        return {};
    s = s.mid(10);
    if (s.endsWith("_hanging_sign"))
        return "hanging_sign";
    if (s.endsWith("_sign"))
        return "sign";
    if (s.endsWith("_banner"))
        return "banner";
    if (s.endsWith("shulker_box"))
        return "shulker_box";
    if (s.endsWith("copper_chest"))
        return "chest";
    return storageCapacity(s) ? s : QString{};
}

const Tag &signMessages(const Tag &original, const QString &key) {
    const auto &text = original.at(key);
    const auto &lines = text.at("messages");
    if ((lines.type &&
         (lines.type != 9 || (lines.element != 8 && lines.element != 10) || lines.list.size() != 4)) ||
        original.at("Text1").type || text.at("filtered_messages").type)
        fail("This sign uses structured, filtered or legacy text. Its original data is protected.");
    for (const auto &line : lines.list)
        if (line.type == 10 &&
            (line.at("text").type != 8 || line.at("extra").type || line.at("click_event").type ||
             line.at("hover_event").type || line.at("clickEvent").type || line.at("hoverEvent").type))
            fail("This sign uses interactive or nested components. Its original data is protected.");
    return lines;
}
QMap<int, int> storageSlots(const Tag &original, int size) {
    if (original.at("LootTable").type || original.at("loot_table").type || original.at("items").type)
        fail("This container uses a loot table or another storage format. Its original data is protected.");
    QMap<int, int> before;
    int index = 0;
    for (auto &item : original.at("Items").list) {
        int i = item.value("Slot");
        if (i < 0 || i >= size || before.contains(i) || item.at("Count").type || item.text("id").isEmpty() ||
            item.value("count", 1) < 1 || item.value("count", 1) > 99)
            fail("Unsupported item format or slot. Original contents are protected.");
        before[i] = index++;
    }
    return before;
}

namespace {
// Only migrate between vanilla blocks with matching payload schemas. A mod
// block named e.g. "example:oak_sign" may use an entirely different schema.
QString tileKind(Id block) {
    auto name = base(nameOf(block));
    if (!name.startsWith("minecraft:") || !blockRegistry().contains(name.mid(10)))
        return {};
    if (name.endsWith("_hanging_sign"))
        return "hanging_sign";
    if (name.endsWith("_sign"))
        return "sign";
    if (name.endsWith("_banner"))
        return "banner";
    if (name.endsWith("_bed"))
        return "bed";
    if (name.endsWith("_skull") || name.endsWith("_head"))
        return "skull";
    if (name == "minecraft:shulker_box" || name.endsWith("_shulker_box"))
        return "shulker_box";
    if (name == "minecraft:chest" || name.endsWith("copper_chest"))
        return "chest";
    if (name == "minecraft:trapped_chest" || name == "minecraft:barrel")
        return name.mid(10);
    if (name == "minecraft:bee_nest" || name == "minecraft:beehive")
        return "beehive";
    return {};
}

bool dataBearing(const Tag &tile) {
    for (const auto &[key, value] : tile.fields) {
        if (key == "id" || key == "x" || key == "y" || key == "z" || key == "keepPacked")
            continue;
        if ((key == "Items" || key == "items") && value.type == 9 && value.list.empty())
            continue;
        return true;
    }
    return false;
}

QString kind(const Tag &t) {
    const auto id = t.text("id");
    return id.startsWith("minecraft:") ? id.mid(10) : id;
}

[[noreturn]] void unsupported(const Tag &e, QString what) {
    fail(QString("Cannot safely transform %1 (%2). Exclude it from this operation.")
             .arg(e.text("id").isEmpty() ? "object data" : e.text("id"), what));
}

QString positionKey(const Tag &e) {
    return e.at("Pos").type ? "Pos" : "pos";
}
bool validVector(const Tag &v, size_t count = 3) {
    return v.type == 9 && v.element == 6 && v.list.size() == count &&
           std::ranges::all_of(v.list, [](const Tag &n) { return std::isfinite(n.asDouble()); });
}
std::optional<Pos> anchor(const Tag &e) {
    const auto &p = e.at("block_pos");
    Pos out;
    if (p.type == 11 && p.bytes.size() == 12) {
        qFromBigEndian<qint32>(p.bytes.constData(), 3, &out[0]);
    } else if (p.type == 9 && p.element == 3 && p.list.size() == 3) {
        for (int i = 0; i < 3; i++)
            out[i] = p.list[i].num;
    } else if (!p.type && e.at("TileX").type == 3 && e.at("TileY").type == 3 && e.at("TileZ").type == 3)
        out = {e.value("TileX"), e.value("TileY"), e.value("TileZ")};
    else
        return {};
    if (glm::any(glm::greaterThan(out, Pos(120000000))) || glm::any(glm::lessThan(out, Pos(-120000000))))
        return {};
    return out;
}
void setAnchor(Tag &e, Pos p) {
    if (e.at("block_pos").type == 11)
        qToBigEndian<qint32>(&p[0], 3, e["block_pos"].bytes.data());
    else if (e.at("block_pos").type == 9)
        e["block_pos"].list = {p.x, p.y, p.z};
    if (e.at("TileX").type) {
        e["TileX"] = p.x;
        e["TileY"] = p.y;
        e["TileZ"] = p.z;
    }
}

void checkEntity(const Tag &e) {
    const auto &position = e.at(positionKey(e));
    if ((!validVector(position) && (position.type || !anchor(e))) || (e.at("Pos").type && e.at("pos").type))
        unsupported(e, "invalid position");
    if ((e.at("block_pos").type || e.at("TileX").type) && !anchor(e))
        unsupported(e, "invalid attachment");
    for (const auto key :
         {"Leash", "leash", "SleepingX", "sleeping_pos", "PatrolTarget", "BoundX", "HomePosX", "HivePos",
          "FlowerPos", "TreasurePosX", "attachment_pos", "Attach", "TravelPosX", "Command"})
        if (e.at(key).type)
            unsupported(e, QString("external reference %1").arg(key));
    if (kind(e).contains(':'))
        unsupported(e, "unknown mod coordinates");
    for (const auto &child : e.at("Passengers").list)
        checkEntity(child);
}

void renewIdentity(Tag &e) {
    auto uuid = QUuid::createUuid();
    const auto bytes = uuid.toRfc4122();
    if (e.at("UUID").type == 11)
        e["UUID"].bytes = bytes;
    else if (e.at("UUID").type == 8)
        e["UUID"] = uuid.toString(QUuid::WithoutBraces);
    else if (e.at("UUID").type)
        unsupported(e, "unknown UUID representation");
    if (e.at("UUIDMost").type || e.at("UUIDLeast").type) {
        e["UUIDMost"] = Tag::scalar(4, qFromBigEndian<qint64>(bytes.constData()));
        e["UUIDLeast"] = Tag::scalar(4, qFromBigEndian<qint64>(bytes.constData() + 8));
    }
    if (e.at("Passengers").type)
        for (auto &child : e["Passengers"].list)
            renewIdentity(child);
}

// Facing in item frames uses the six-direction codec. Paintings use the
// horizontal codec (south, west, north, east), including in Java 26.3.
const QStringList directions{"down", "up", "north", "south", "west", "east"};
constexpr int paintingDir[]{3, 4, 2, 5};
const Pos normal[]{{0, -1, 0}, {0, 1, 0}, {0, 0, -1}, {0, 0, 1}, {-1, 0, 0}, {1, 0, 0}};
int facing(const Tag &e) {
    const auto &f = e.at(e.at("Facing").type ? "Facing" : "facing");
    if (f.type == 8)
        return directions.indexOf(f.str);
    if (f.type < 1 || f.type > 3 || f.num < 0 || f.num > 5)
        return -1;
    return kind(e) == "painting" ? (f.num < 4 ? paintingDir[f.num] : -1) : f.num;
}
void turnFacing(Tag &e, Transform t) {
    auto dir = facing(e);
    if (dir < 0)
        unsupported(e, "unknown facing");
    if (dir < 2) {
        if (e.at("ItemRotation").type || e.at("Item").type)
            unsupported(e, "floor or ceiling frame with contents");
        return;
    }
    int old = std::find(std::begin(paintingDir), std::end(paintingDir), dir) - std::begin(paintingDir);
    int turned = (t == Transform::Rotate ? old + 1 : (t == Transform::MirrorX ? 4 : 6) - old) % 4;
    auto &f = e[e.at("Facing").type ? "Facing" : "facing"];
    if (f.type == 8)
        f.str = directions[paintingDir[turned]];
    else
        f.num = kind(e) == "painting" ? turned : paintingDir[turned];
    if (t != Transform::Rotate && e.at("ItemRotation").type)
        e["ItemRotation"].num = (8 - e.value("ItemRotation") % 8) % 8;
}

float angle(const Tag &n) {
    return std::bit_cast<float>(quint32(n.num));
}
void mirrorPose(Tag &e) {
    auto &pose = e["Pose"];
    auto reflected = pose;
    for (const auto key : {"Head", "Body", "LeftArm", "LeftLeg", "RightArm", "RightLeg"}) {
        const auto dest = QString(key).replace("Left", "@").replace("Right", "Left").replace("@", "Right");
        if (!pose.at(key).type) {
            reflected.fields.erase(dest);
            continue;
        }
        auto &v = reflected[dest] = pose.at(key);
        if (v.element != 5 || v.list.size() != 3)
            unsupported(e, "unknown armor stand pose");
        for (int i : {1, 2})
            v.list[i] = Tag::real(-angle(v.list[i]));
    }
    pose = std::move(reflected);
}

void transformEntity(Tag &e, Pos size, Transform t) {
    const auto id = kind(e);
    if (t != Transform::Rotate && id.endsWith("_display"))
        unsupported(e, "mirroring a display can reverse its local axes");
    if (t != Transform::Rotate && id == "painting")
        unsupported(e, "mirror depends on painting width");
    if (auto p = anchor(e))
        setAnchor(e, transformedPosition(*p, size, t));
    else if (e.at("block_pos").type || e.at("TileX").type)
        unsupported(e, "invalid attachment");
    for (const auto &key : {positionKey(e), QString("Motion")}) {
        if (!e.at(key).type)
            continue;
        auto &vec = e[key];
        if (!validVector(vec))
            unsupported(e, "invalid " + key);
        const auto x = vec.list[0].asDouble(), z = vec.list[2].asDouble();
        const auto extent = key == "Motion" ? Pos(0) : size;
        if (t == Transform::Rotate) {
            vec.list[0] = Tag::dbl(extent.z - z);
            vec.list[2] = Tag::dbl(x);
        } else if (t == Transform::MirrorX)
            vec.list[0] = Tag::dbl(extent.x - x);
        else
            vec.list[2] = Tag::dbl(extent.z - z);
    }
    if (!e.at("Rotation").type) {
        e["Rotation"] = Tag::array(5);
        e["Rotation"].list = {Tag::real(0), Tag::real(0)};
    }
    auto &rot = e["Rotation"];
    if (rot.list.size() != 2 || rot.element != 5 || !std::isfinite(angle(rot.list.front())))
        unsupported(e, "invalid Rotation");
    auto yaw = angle(rot.list.front());
    yaw = t == Transform::Rotate ? yaw + 90 : (t == Transform::MirrorX ? -yaw : 180 - yaw);
    rot.list.front() = Tag::real(std::remainder(yaw, 360.f));
    if (e.at("Facing").type || e.at("facing").type)
        turnFacing(e, t);
    if (t != Transform::Rotate && id == "armor_stand" && e.at("Pose").type)
        mirrorPose(e);
    if (e.at("Passengers").type)
        for (auto &child : e["Passengers"].list)
            transformEntity(child, size, t);
}
} // namespace

std::optional<Tag> compatibleTile(Id from, Id to, const Tag *existing) {
    if (!existing || !from || !to)
        return {};
    if (base(nameOf(from)) == base(nameOf(to)))
        return *existing;
    auto a = tileKind(from), b = tileKind(to);
    if (a.isEmpty() || b.isEmpty() || (!kind(*existing).isEmpty() && kind(*existing) != a))
        return {};
    auto family = [](QString k) {
        if (k == "hanging_sign")
            return QString("sign");
        if (k == "trapped_chest" || k == "barrel")
            return QString("chest");
        return k;
    };
    if (family(a) != family(b))
        return {};
    auto result = *existing;
    if (a != b || result.text("id").isEmpty())
        result["id"] = "minecraft:" + b;
    return result;
}

void checkTileMove(const Tag &data) {
    auto id = kind(data);
    if (dataBearing(data) &&
        (id.contains(':') || id == "command_block" || data.at("ExitPortal").type ||
         data.at("exit_portal").type || data.at("flower_pos").type || data.at("FlowerPos").type))
        unsupported(data, "references to other positions");
}

Tag transformedTile(Tag data, Transform t) {
    checkTileMove(data);
    const auto id = kind(data);
    if (id == "structure_block" || id == "jigsaw" || id == "piston")
        unsupported(data, "directional block entity data");
    if (id == "skull" && data.at("Rot").type) {
        const auto a = data.value("Rot");
        if (a < 0 || a > 15)
            unsupported(data, "invalid skull angle");
        data["Rot"].num = (t == Transform::Rotate ? a + 4 : (t == Transform::MirrorX ? 16 : 24) - a) % 16;
    }
    return data;
}

bool entityInside(const Tag &e, Box area) {
    if (auto p = anchor(e))
        return area.has(*p);
    const auto &v = e.at(positionKey(e));
    if (!validVector(v))
        return false;
    for (int i = 0; i < 3; ++i) {
        auto n = v.list[i].asDouble();
        if (n < area.lo[i] || n >= area.hi[i] + 1.)
            return false;
    }
    return true;
}

Tag shiftedEntity(Tag e, Pos by) {
    if (by == Pos(0))
        return e;
    for (const auto key : {"Pos", "pos"})
        if (e.at(key).type) {
            auto &v = e[key];
            if (!validVector(v))
                unsupported(e, "invalid position");
            for (int i = 0; i < 3; i++)
                v.list[i] = Tag::dbl(v.list[i].asDouble() + by[i]);
        }
    if (auto p = anchor(e))
        setAnchor(e, *p + by);
    else if (e.at("block_pos").type || e.at("TileX").type)
        unsupported(e, "invalid attachment");
    if (e.at("Passengers").type)
        for (auto &child : e["Passengers"].list)
            child = shiftedEntity(std::move(child), by);
    return e;
}

Tag captureEntities(const World &w, Box area) {
    auto result = Tag::array();
    for (const auto &e : w.entities.list)
        if (entityInside(e, area))
            result.list.push_back(shiftedEntity(e, -area.lo));
    return result;
}

void removeEntities(World &w, Box area) {
    std::erase_if(w.entities.list, [&](const Tag &e) { return entityInside(e, area); });
}

void stampEntities(World &w, const Tag &entities, Pos origin, bool duplicate) {
    std::vector<Tag> additions;
    for (const auto &e : entities.list) {
        checkEntity(e);
        auto copy = shiftedEntity(e, origin);
        if (!entityInside(copy, {Pos(-30000000), Pos(30000000)}))
            unsupported(e, "destination outside the coordinate limits");
        if (duplicate)
            renewIdentity(copy);
        additions.push_back(std::move(copy));
    }
    w.entities.list.insert(w.entities.list.end(), std::make_move_iterator(additions.begin()),
                           std::make_move_iterator(additions.end()));
}

void transformEntities(Tag &entities, Pos size, Transform t) {
    auto changed = entities;
    auto extent = size;
    if (t == Transform::Rotate)
        std::swap(extent.x, extent.z);
    for (auto &e : changed.list) {
        checkEntity(e);
        transformEntity(e, size, t);
        // A pivot exactly on the lower face can land on the excluded upper
        // face. Never let the next copy or turn silently leave it behind.
        if (!entityInside(e, Box({}, extent - 1)))
            unsupported(e, "pivot would leave the selection. Include a one-block margin");
    }
    entities = std::move(changed);
}

namespace {
bool preservesTile(const World &w, Pos p, Id from, const Tag &old) {
    auto now = w.tile(p);
    if (!now)
        return false;
    if (*now == old && w.get(p) == from)
        return true;
    auto expected = compatibleTile(from, w.get(p), &old);
    if (!expected)
        return false;
    // Formats can omit or regenerate the absolute position fields.
    auto actual = *now;
    for (auto k : {"x", "y", "z"}) {
        actual.fields.erase(k);
        expected->fields.erase(k);
    }
    return actual == *expected;
}
} // namespace
std::optional<Pos> entityCell(const Tag &e) {
    if (auto p = anchor(e))
        return legal(*p) ? p : std::nullopt;
    auto &v = e.at(positionKey(e));
    if (!validVector(v))
        return {};
    Pos p;
    for (int i = 0; i < 3; i++) {
        const auto n = std::floor(v.list[i].asDouble());
        if (std::abs(n) > 30000000)
            return {};
        p[i] = int(n);
    }
    return p;
}
Pos entityNormal(const Tag &e) {
    if (auto d = facing(e); d >= 0)
        return normal[d];
    if (e.at("Facing").type || e.at("facing").type)
        return {};
    // Defaults used when Java 26.3 loads a missing direction.
    auto id = kind(e);
    if (id == "painting")
        return normal[3];
    if (id == "item_frame" || id == "glow_item_frame")
        return normal[0];
    return {};
}
Box entityFootprint(const Tag &e) {
    auto p = entityCell(e);
    if (!p)
        return {};
    auto id = kind(e);
    if (id == "armor_stand" && !e.value("Small") && !e.value("Marker"))
        return {*p, *p + dirs[2]};
    if (id != "painting")
        return {*p, *p};
    // Vanilla painting_variant sizes from the 26.3 registry. The attachment
    // cell is offset half a block toward the lower edge for even dimensions.
    static const auto sizes = [] {
        QHash<QString, QSize> table;
        auto add = [&](int w, int h, QString names) {
            for (const auto &name : names.split(' '))
                table.insert(name, QSize(w, h));
        };
        add(1, 2, "graham prairie_ride wanderer");
        add(2, 1, "courbet creebet pool sea sunset");
        add(2, 2, "baroque bust earth fire humble match skull_and_roses stage void water wind wither");
        add(3, 3, "bouquet cavebird cotan dennis endboss fern owlemons sunflowers tides");
        add(3, 4, "backyard pond");
        add(4, 2, "changing fighters finding lowmist passage");
        add(4, 3, "donkey_kong skeleton");
        add(4, 4, "burning_skull orb pigscene pointer unpacked");
        return table;
    }();
    auto name = e.text("variant");
    if (name.startsWith("minecraft:"))
        name.remove(0, 10);
    auto size = sizes.value(name, QSize(1, 1));
    auto n = entityNormal(e);
    Pos side(n.z, 0, -n.x);
    auto lo = *p - side * ((size.width() - 1) / 2) - dirs[2] * ((size.height() - 1) / 2);
    return {lo, lo + side * (size.width() - 1) + dirs[2] * (size.height() - 1)};
}
std::optional<Pos> entitySupport(const Tag &e) {
    auto p = entityCell(e);
    if (!p)
        return {};
    auto id = kind(e);
    if (id == "armor_stand" && !e.value("Marker") && !e.value("NoGravity"))
        return *p + dirs[3];
    if (id == "painting" || ((id == "item_frame" || id == "glow_item_frame") && !e.value("Fixed")))
        if (auto n = entityNormal(e); n != Pos(0))
            return *p - n;
    return {};
}
Box entityBounds(const Tag &entities) {
    Box result;
    for (const auto &entity : entities.list) {
        if (auto p = entityCell(entity))
            result.add(*p);
        auto children = entityBounds(entity.at("Passengers"));
        if (children.valid()) {
            result.add(children.lo);
            result.add(children.hi);
        }
    }
    return result;
}

DetailLoss detailLoss(const World &w, std::optional<Box> transferred) {
    DetailLoss out;
    if (!w.active)
        return out;
    if (!transferred)
        transferred = w.active->transferred;
    Set seen;
    auto protect = [&](Pos p) {
        if (seen.insert(p).second)
            out.cells.append(p);
    };
    const auto &changes = w.active->changes;
    for (const auto &[key, chunk] : changes)
        if (chunk)
            for (const auto &[i, tile] : chunk->tiles) {
                Pos p = key * 16 + local(i);
                if ((!transferred || !transferred->has(p)) && dataBearing(tile) &&
                    !preservesTile(w, p, chunk->cells[i], tile))
                    protect(p);
            }
    QStringList reasons;
    if (!out.cells.empty())
        reasons << "discard block data such as text or inventory";

    // Match payloads as a multiset. Some objects arrive without UUIDs and
    // more than one object can legitimately occupy a cell.
    const auto &before = w.active->entities.list;
    QHash<QByteArray, int> remaining;
    const bool changed = before != w.entities.list;
    if (changed && !before.empty())
        for (const auto &e : w.entities.list)
            ++remaining[encode(e)];
    bool stranded = false;
    for (size_t i = 0; i < before.size(); ++i) {
        const auto &e = before[i];
        if (changed && --remaining[encode(e)] < 0 && !(transferred && entityInside(e, *transferred)))
            out.removed.append(i);
        if (transferred && entityInside(e, *transferred))
            continue;
        auto cell = entityCell(e);
        if (!cell)
            continue;
        auto check = [&](Pos p, bool support) {
            const auto it = changes.find(section(p));
            if (it == changes.end())
                return;
            Id old = it->second ? it->second->cells[offset(p)] : 0;
            if ((support && old && !w.get(p)) || (!support && !old && w.get(p))) {
                stranded = true;
                protect(p);
            }
        };
        auto support = entitySupport(e);
        auto stand = kind(e) == "armor_stand";
        if ((stand && !e.value("Marker")) || support)
            entityFootprint(e).each([&](Pos p) {
                check(p, false);
                if (support && (!stand || p == *cell))
                    check(*support + (p - *cell), true);
            });
    }
    if (!out.removed.empty())
        reasons << "remove entities";
    if (stranded)
        reasons << "obstruct an entity or remove its support";
    out.reason = reasons.join(" or ");
    return out;
}

void skipDetailLoss(World &w, const DetailLoss &loss) {
    if (!w.active)
        return;
    for (Pos p : loss.cells) {
        const auto &old = w.active->changes.at(section(p));
        const int i = offset(p);
        if (old && old->tiles.contains(i))
            w.put(p, old->cells[i], &old->tiles.at(i));
        else
            w.put(p, old ? old->cells[i] : 0);
    }
    // A replacement may carry the same UUID as the removed object. Restore
    // this transaction's complete object set to keep identity and attachments.
    if (!loss.removed.isEmpty())
        w.entities = w.active->entities;
}
