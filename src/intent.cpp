#include "world.h"
#include "details.h"

namespace {
qsizetype indexOf(Box b, Pos p) {
    auto q = p - b.lo, s = b.size();
    return (qsizetype(q.y) * s.z + q.z) * s.x + q.x;
}

void addSlice(PlacementIntent &dest, const IntentRegion &src, Box slice) {
    if (slice == src.area) {
        dest.regions.append(src);
        return;
    }
    IntentRegion r{src.name, slice};
    if (!src.mask.isEmpty()) {
        r.mask.resize(qsizetype(slice.volume()));
        slice.each([&](Pos p) { r.mask.setBit(indexOf(slice, p), src.covers(p)); });
        if (!r.mask.count(true))
            return;
    }
    dest.regions.append(std::move(r));
}
} // namespace

bool IntentRegion::covers(Pos p) const {
    return area.has(p) && (mask.isEmpty() || mask.testBit(indexOf(area, p)));
}

bool PlacementIntent::clears(Pos p) const {
    return std::any_of(regions.cbegin(), regions.cend(), [&](auto &r) { return r.covers(p); });
}

Box PlacementIntent::bounds() const {
    Box b;
    for (const auto &r : regions) {
        b.add(r.area.lo);
        b.add(r.area.hi);
    }
    return b;
}

Box deliveryBounds(const World &w) {
    Box b = w.bounds();
    if (!w.intent.empty()) {
        auto extra = w.intent.bounds();
        b.add(extra.lo);
        b.add(extra.hi);
    }
    auto entities = entityBounds(w.entities);
    if (entities.valid()) {
        b.add(entities.lo);
        b.add(entities.hi);
    }
    return b;
}

void PlacementIntent::mark(Box area, bool clear, QString name) {
    if (!area.valid())
        return;
    if (!legal(area.lo) || !legal(area.hi))
        fail("Placement region exceeds the project limits.");
    if (clear && area.volume() > 600000000)
        fail("Mark a smaller region (up to 600 million cells).");
    PlacementIntent next;
    for (const auto &r : std::as_const(regions)) {
        auto b = r.area;
        if (!area.intersects(b)) {
            next.regions.append(r);
            continue;
        }
        // Peel off up to six disjoint faces. A single cut in a wide clear
        // area never needs a bitmap or a scan of all its cells.
        for (int a = 0; a < 3; ++a) {
            if (b.lo[a] < area.lo[a]) {
                Box piece = b;
                piece.hi[a] = area.lo[a] - 1;
                addSlice(next, r, piece);
                b.lo[a] = area.lo[a];
            }
            if (b.hi[a] > area.hi[a]) {
                Box piece = b;
                piece.lo[a] = area.hi[a] + 1;
                addSlice(next, r, piece);
                b.hi[a] = area.hi[a];
            }
        }
    }
    if (clear)
        next.regions.append({std::move(name), area});
    regions.swap(next.regions);
}

PlacementIntent PlacementIntent::clipped(Box area, Pos offset) const {
    PlacementIntent result;
    for (const auto &r : regions)
        if (area.intersects(r.area))
            addSlice(result, r, {glm::max(area.lo, r.area.lo), glm::min(area.hi, r.area.hi)});
    if (offset != Pos(0))
        result.translate(offset);
    return result;
}

void PlacementIntent::translate(Pos delta) {
    for (auto &r : regions) {
        r.area.lo += delta;
        r.area.hi += delta;
    }
}

void PlacementIntent::transform(Pos size, Transform t) {
    auto turn = [&](Pos p) { return transformedPosition(p, size, t); };
    for (auto &r : regions) {
        Box b(turn(r.area.lo), turn(r.area.hi));
        if (!r.mask.isEmpty()) {
            QBitArray mask(r.mask.size());
            r.area.each([&](Pos p) { mask.setBit(indexOf(b, turn(p)), r.covers(p)); });
            r.mask.swap(mask);
        }
        r.area = b;
    }
}

void PlacementIntent::append(const PlacementIntent &other) {
    for (const auto &r : other.regions)
        if (!legal(r.area.lo) || !legal(r.area.hi))
            fail("Placement region exceeds the project limits.");
    regions.append(other.regions);
}

Map<QBitArray> coverageSections(const PlacementIntent &intent, Box area) {
    Map<QBitArray> sections;
    for (const auto &r : intent.regions) {
        if (!r.area.intersects(area))
            continue;
        Box b(glm::max(area.lo, r.area.lo), glm::min(area.hi, r.area.hi));
        Box keys(section(b.lo), section(b.hi));
        if (keys.volume() > 150001)
            fail("Placement spans too many sections. Export a smaller selection.");
        keys.each([&](Pos k) {
            Box part(glm::max(b.lo, k * 16), glm::min(b.hi, k * 16 + 15));
            if (sections.size() >= 150001 && !sections.contains(k))
                fail("Placement spans too many sections. Export a smaller selection.");
            auto &bits = sections[k];
            if (part.volume() == 4096 && r.mask.isEmpty())
                bits.fill(true, 4096);
            else {
                if (bits.isEmpty())
                    bits.resize(4096);
                part.each([&](Pos p) {
                    if (r.covers(p))
                        bits.setBit(offset(p));
                });
            }
        });
    }
    return sections;
}

namespace {
qint64 countUnion(const World &w, PlacementIntent pending) {
    // Count large clear boxes arithmetically and subtract them from other
    // regions to avoid both double counting and a bitmap of an entire site.
    qint64 total = 0;
    while (!pending.empty()) {
        const auto &r = pending.regions.constLast();
        if (pending.regions.size() > 1 && (!r.mask.isEmpty() || pending.regions.size() > 64))
            break;
        Box b = r.area;
        total += r.mask.isEmpty() ? qint64(b.volume()) : r.mask.count(true);
        w.visit(b, [&](Pos p, Id) {
            if (r.covers(p))
                --total;
        });
        pending.regions.removeLast();
        if (!pending.empty())
            pending.mark(b, false);
    }
    if (pending.empty())
        return total;
    // Bound temporary memory even for sparse clear masks across distant sites.
    Box b = pending.bounds();
    double cost = 0;
    for (const auto &r : std::as_const(pending.regions))
        cost += Box(section(r.area.lo), section(r.area.hi)).volume();
    if (cost > 8192 && Box(section(b.lo), section(b.hi)).volume() > 8192) {
        auto size = b.size();
        int axis = size.x > size.z ? 0 : 2;
        if (size.y > size[axis])
            axis = 1;
        Box left = b, right = b;
        left.hi[axis] = b.lo[axis] + size[axis] / 2 - 1;
        right.lo[axis] = left.hi[axis] + 1;
        return total + countUnion(w, pending.clipped(left)) + countUnion(w, pending.clipped(right));
    }
    for (const auto &[k, bits] : coverageSections(pending, b)) {
        total += bits.count(true);
        if (auto c = w.chunks.find(k); c != w.chunks.end())
            for (int i = 0; i < 4096; ++i)
                if (bits.testBit(i) && c->second->cells[i])
                    --total;
    }
    return total;
}
} // namespace

qint64 clearCount(const World &w, Box area) {
    return w.intent.empty() || !area.valid() ? 0 : countUnion(w, w.intent.clipped(area));
}
