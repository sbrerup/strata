#include "parts.h"
#include "placement.h"
#include "details.h"

int sourcePart(const World &w, Box source) {
    for (int i = 0; i < w.parts.size(); ++i)
        if (w.parts[i].source == source)
            return i;
    return -1;
}
Box selectionBounds(const World &w) {
    auto b = deliveryBounds(w);
    for (const auto &part : w.parts)
        for (int i = -1; i < part.copies.size(); ++i) {
            auto area = part.occurrence(i);
            b.add(area.lo);
            b.add(area.hi);
        }
    return b;
}

static void checkDestination(const World &w, Box from, Box to) {
    if (!legal(to.lo) || !legal(to.hi))
        fail("The part would leave the project limits.");
    to.each([&](Pos p) {
        if (!from.has(p) && w.get(p))
            fail("A linked region would cover existing blocks at " + coords(p, ", ") +
                 ". Move to empty space or detach the copy first.");
    });
}

void validateParts(const QList<Part> &parts) {
    QSet<QString> names, ids;
    QList<Box> linked;
    if (parts.size() > 1024)
        fail("A project can have up to 1,024 named parts");
    for (const auto &part : parts) {
        auto key = part.name.trimmed().toCaseFolded();
        if (key.isEmpty() || part.name.size() > 80 || names.contains(key))
            fail("Choose a unique part name of 1–80 characters");
        names.insert(key);
        if (QUuid(part.uid).isNull() || ids.contains(part.uid))
            fail("Invalid or duplicate part identifier");
        ids.insert(part.uid);
        if (part.basis < 0 || part.basis > 7)
            fail("Invalid part orientation");
        if (!part.source.valid() || !legal(part.source.lo) || !legal(part.source.hi))
            fail("Part bounds are outside the project limits");
        const Box pivotRange({}, 2 * (part.source.size() - 1));
        if (!pivotRange.has(part.pivot()))
            fail("The pivot must lie within its part.");
        QSet<QString> copyIds;
        for (auto [i, key] : part.copyIds.asKeyValueRange()) {
            if (i < 0 || i >= part.copies.size() || QUuid(key).isNull() || copyIds.contains(key))
                fail("Invalid copy identifier");
            copyIds.insert(key);
        }
        for (auto [i, o] : part.orientations.asKeyValueRange())
            if (i < 0 || i >= part.copies.size() || o < 0 || o > 7)
                fail("Invalid copy orientation");
        for (auto [i, areas] : part.overrides.asKeyValueRange()) {
            if (i < 0 || i >= part.copies.size() || areas.size() > 1024)
                fail("Invalid copy exceptions");
            Box bounds({}, part.occurrence(i).size() - 1);
            for (auto b : areas)
                if (!b.valid() || !bounds.has(b.lo) || !bounds.has(b.hi))
                    fail("Protected region is outside the copy");
        }
        if (part.copies.empty())
            continue; // Named selections may include other parts.
        if (part.copies.size() > 1024 || linked.size() + part.copies.size() + 1 > 4096 ||
            part.source.volume() * part.copies.size() > 32000000)
            fail("Use fewer linked copies or a smaller source");
        for (int i = -1; i < part.copies.size(); ++i) {
            if (i >= 0 && !legal(part.copies[i]))
                fail("A linked copy is outside the project limits");
            auto b = part.occurrence(i);
            if (!legal(b.hi))
                fail("A linked copy is outside the project limits");
            for (const auto &existing : std::as_const(linked))
                if (b.intersects(existing))
                    fail("Linked parts and their copies cannot overlap. Change the gap or detach a copy.");
            linked.append(b);
        }
    }
}

void moveParts(World &w, Box area, Pos offset) {
    for (auto &part : w.parts) {
        for (int i = -1; i < part.copies.size(); ++i) {
            auto b = part.occurrence(i);
            if (!area.has(b.lo) || !area.has(b.hi))
                continue;
            if (!part.copies.empty())
                checkDestination(w, area, {b.lo + offset, b.hi + offset});
            if (i < 0)
                part.source = {b.lo + offset, b.hi + offset};
            else
                part.copies[i] += offset;
        }
    }
    validateParts(w.parts);
}

Pos transformOffset(const World &w, Box area, Transform transform, int sourceIndex) {
    if (sourceIndex < 0 || !w.parts.at(sourceIndex).pivotTwice)
        return {};
    const auto pivot = w.parts.at(sourceIndex).pivot();
    const auto delta = pivot - transformedPosition(pivot, 2 * area.size() - 1, transform);
    if (delta.x % 2 || delta.z % 2)
        fail("Move the pivot onto a block center or a grid corner before rotating.");
    return delta / 2;
}

void transformParts(World &w, Box area, Transform transform, Pos translation) {
    auto shift = [&](Pos p) {
        return area.lo + translation + transformedPosition(p - area.lo, area.size(), transform);
    };
    int turn = transform == Transform::Rotate ? 1 : transform == Transform::MirrorX ? 4 : 6;
    int inverse = turn == 1 ? 3 : turn;
    for (auto &part : w.parts) {
        const auto original = part;
        bool sourceTurns = area.has(original.source.lo) && area.has(original.source.hi);
        for (int i = -1; i < original.copies.size(); ++i) {
            auto b = original.occurrence(i);
            bool turns = area.has(b.lo) && area.has(b.hi);
            if (turns) {
                auto next = Box(shift(b.lo), shift(b.hi));
                if (!original.copies.empty())
                    checkDestination(w, area, next);
                if (i < 0) {
                    part.source = next;
                    part.basis = composeOrientation(turn, original.basis);
                    if (part.pivotTwice)
                        part.pivotTwice = transformedPosition(original.pivot(), 2 * b.size() - 1, transform);
                } else {
                    part.copies[i] = next.lo;
                    if (part.overrides.contains(i))
                        for (auto &region : part.overrides[i])
                            region = Box(orientedLocal(region.lo, b.size(), turn),
                                         orientedLocal(region.hi, b.size(), turn));
                }
            }
            if (i >= 0 && (turns || sourceTurns)) {
                // Rebase each copy against the new source frame. Turning the
                // source alone must leave the other instances in place.
                int o =
                    composeOrientation(turns ? turn : 0, composeOrientation(original.orientations.value(i),
                                                                            sourceTurns ? inverse : 0));
                if (o)
                    part.orientations[i] = o;
                else
                    part.orientations.remove(i);
            }
        }
    }
    validateParts(w.parts);
}

StackLayout stackLayout(Box source, int direction, int count, int gap) {
    if (!source.valid() || !legal(source.lo) || !legal(source.hi) || direction < 0 || direction >= 6 ||
        count < 1 || count > 1024 || gap < 0 || gap > 10000)
        fail("Invalid stack parameters");
    auto step = dirs[direction] * (source.size() + gap);
    auto last = glm::i64vec3(step) * glm::i64(count);
    if (glm::any(glm::greaterThan(glm::abs(last), glm::i64vec3(60000000))) || !legal(source.lo + Pos(last)) ||
        !legal(source.hi + Pos(last)))
        fail("Copies exceed coordinate limits");
    StackLayout layout{source, {}};
    for (int i = 1; i <= count; ++i)
        layout.copies << source.lo + i * step;
    layout.extent.add(source.lo + Pos(last));
    layout.extent.add(source.hi + Pos(last));
    return layout;
}

void stackCopies(World &w, Box source, int direction, int count, int gap, QString linkName) {
    auto layout = stackLayout(source, direction, count, gap);
    if (source.volume() > 32000000 && w.count > 8000000)
        fail("Stack a smaller region");
    Pattern p;
    p.copy(w, source);
    if (p.blocks.empty())
        fail("Select some blocks to repeat");
    if (p.blocks.size() * count > 32000000)
        fail("Stack fewer than 32 million blocks");
    if (!linkName.isEmpty()) {
        int index = sourcePart(w, source);
        if (index < 0) {
            index = w.parts.size();
            w.parts.append({linkName.trimmed(), source, {}});
        }
        w.parts[index].copies += layout.copies;
        validateParts(w.parts);
        // A linked occurrence owns its entire volume, including holes. Never
        // turn unrelated existing scenery into part of a future refresh.
        for (auto to : layout.copies)
            Box(to, to + p.size - 1).each([&](Pos q) {
                if (w.get(q))
                    fail("A linked copy would overlap existing blocks. Adjust the spacing or use an unlinked "
                         "stack.");
            });
    }
    for (auto to : layout.copies)
        p.stamp(w, to);
    w.selection = layout.extent;
}

bool matchesCopyState(Id actual, Id expected, bool autoJoin) {
    if (actual == expected)
        return true;
    if (!autoJoin || !autoConnects(actual) || !autoConnects(expected) ||
        base(nameOf(actual)) != base(nameOf(expected)))
        return false;
    // Adjacent copies have different neighbors. Connection properties are local
    // to the occurrence, while waterlogging and other explicit choices travel.
    auto comparable = [](Id id) {
        static QHash<Id, Props> cache;
        if (auto it = cache.constFind(id); it != cache.cend())
            return it.value();
        auto props = stateDefaults(id);
        for (auto key : {"north", "south", "east", "west", "up"})
            props.remove(key);
        cache.insert(id, props);
        return props;
    };
    return comparable(actual) == comparable(expected);
}

namespace {
bool sameData(const Tag *a, const Tag *b) {
    if (!a || !b)
        return a == b;
    auto data = [](Tag t) {
        for (auto axis : {"x", "y", "z"})
            t.fields.erase(axis);
        return encode(t);
    };
    return data(*a) == data(*b);
}

// Preview and apply walk the same cells. All source and destination boxes are disjoint.
template <typename Change> void differences(const World &w, const Part &part, bool autoJoin, Change change) {
    QHash<quint32, Id> rotations;
    for (int i = 0; i < part.copies.size(); ++i) {
        Pos origin = part.copies.at(i);
        int orientation = part.orientations.value(i);
        auto protectedBoxes = part.overrides.value(i);
        part.source.each([&](Pos src) {
            Pos local = orientedLocal(src - part.source.lo, part.source.size(), orientation);
            for (auto b : protectedBoxes)
                if (b.has(local))
                    return;
            Pos dst = origin + local;
            Id before = w.get(dst), after = w.get(src);
            if (orientation && after) {
                auto key = quint32(after) * 8 + orientation;
                if (!rotations.contains(key))
                    rotations.insert(key, orientedState(after, orientation));
                after = rotations.value(key);
            }
            bool differs = !matchesCopyState(before, after, autoJoin);
            const Tag *tile = w.tile(src);
            std::optional<Tag> oriented;
            if (tile) {
                checkTileMove(*tile);
                if (orientation) {
                    oriented = *tile;
                    if (orientation & 4)
                        oriented = transformedTile(std::move(*oriented), Transform::MirrorX);
                    for (int step = 0; step < (orientation & 3); ++step)
                        oriented = transformedTile(std::move(*oriented), Transform::Rotate);
                    tile = &*oriented;
                }
            }
            bool clear = !after && w.intent.clears(src);
            if (differs || (after && !sameData(tile, w.tile(dst))) ||
                (!after && clear != w.intent.clears(dst)))
                change(dst, before, after, tile, i, clear);
        });
    }
}
QList<QByteArray> signatures(const Tag &objects) {
    QList<QByteArray> out;
    for (auto e : objects.list) {
        for (auto key : {"UUID", "uuid", "UUIDMost", "UUIDLeast"})
            e.fields.erase(key);
        out << encode(e);
    }
    std::sort(out.begin(), out.end());
    return out;
}
template <class Fn> void objectDifferences(const World &w, const Part &part, Fn change) {
    if (w.entities.list.empty())
        return;
    auto source = captureEntities(w, part.source);
    for (int i = 0; i < part.copies.size(); ++i) {
        auto expected = source;
        auto area = part.occurrence(i);
        auto size = part.source.size();
        int orientation = part.orientations.value(i);
        if (orientation & 4)
            transformEntities(expected, size, Transform::MirrorX);
        for (int turn = 0; turn < (orientation & 3); ++turn) {
            transformEntities(expected, size, Transform::Rotate);
            std::swap(size.x, size.z);
        }
        auto original = captureEntities(w, area);
        auto regions = part.overrides.value(i);
        auto within = [&](const Tag &e) {
            return std::ranges::any_of(regions, [&](Box b) { return entityInside(e, b); });
        };
        std::erase_if(expected.list, within);
        std::erase_if(original.list, within);
        if (signatures(original) != signatures(expected))
            change(i, area, expected, within, int(std::max(original.list.size(), expected.list.size())));
    }
}
} // namespace

PartChanges compareCopies(const World &w, const Part &part, bool autoJoin) {
    PartChanges result;
    result.perCopy.resize(part.copies.size());
    differences(w, part, autoJoin, [&](Pos dst, Id before, Id after, const Tag *, int i, bool) {
        ++result.perCopy[i];
        if (!before && after)
            ++result.added;
        else if (before && !after)
            ++result.removed;
        else
            ++result.replaced;
        if (result.sample.size() < 256)
            result.sample.append(dst);
    });
    objectDifferences(w, part, [&](int i, Box area, const Tag &, auto, int n) {
        result.objects += n;
        result.perCopy[i] += n;
        if (result.sample.size() < 256)
            result.sample << area.lo;
    });
    return result;
}

void updateCopies(World &w, const Part &part, bool autoJoin) {
    differences(w, part, autoJoin, [&](Pos dst, Id before, Id after, const Tag *tile, int, bool clear) {
        if (before == after && !tile)
            w.put(dst, 0);
        w.put(dst, after, tile);
        if (!after && clear != w.intent.clears(dst))
            w.intent.mark({dst, dst}, clear);
    });
    objectDifferences(w, part, [&](int, Box area, const Tag &expected, auto within, int) {
        std::erase_if(w.entities.list, [&](const Tag &e) {
            return entityInside(e, area) && !within(shiftedEntity(e, -area.lo));
        });
        stampEntities(w, expected, area.lo);
    });
}
