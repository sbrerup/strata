#include "parts.h"

namespace {
Tag vectorTag(Pos p) {
    Tag t;
    t["x"] = p.x;
    t["y"] = p.y;
    t["z"] = p.z;
    return t;
}
Pos vectorOf(const Tag &t) {
    for (auto axis : {"x", "y", "z"})
        if (t.at(axis).type != 3)
            fail("Missing part coordinate");
    return {t.value("x"), t.value("y"), t.value("z")};
}
} // namespace

// Horizontal symmetries are a mirror about X followed by 0-3 clockwise turns.
// The formulas operate on local cell coordinates, including non-square footprints.
int composeOrientation(int after, int before) {
    int turns = (after & 3) + ((after & 4) ? -(before & 3) : (before & 3));
    return ((after ^ before) & 4) | ((turns + 4) & 3);
}
Pos orientedLocal(Pos p, Pos size, int orientation) {
    if (orientation & 4)
        p.x = size.x - 1 - p.x;
    for (int i = 0; i < (orientation & 3); ++i) {
        p = transformedPosition(p, size, Transform::Rotate);
        std::swap(size.x, size.z);
    }
    return p;
}
Id orientedState(Id id, int orientation) {
    if (!id || !orientation)
        return id;
    if (orientation & 4)
        id = transformState(id, Transform::MirrorX);
    for (int i = 0; i < (orientation & 3); ++i)
        id = transformState(id, Transform::Rotate);
    return id;
}
void Part::detach(int index) {
    auto shift = [&](auto &values) {
        values.remove(index);
        for (auto k : values.keys())
            if (k > index) {
                auto value = values.take(k);
                values.insert(k - 1, value);
            }
    };
    shift(orientations);
    shift(overrides);
    shift(copyIds);
    copies.removeAt(index);
}
void writePartFields(Tag &entry, const Part &part) {
    entry["UID"] = part.uid;
    entry["Basis"] = part.basis;
    if (part.pivotTwice)
        entry["LocalPivot2"] = vectorTag(*part.pivotTwice);
    auto &copies = entry["Copies"].list;
    for (int i = 0; i < part.copies.size(); ++i) {
        auto &copy = copies.at(i);
        if (part.copyIds.contains(i))
            copy["UID"] = part.copyIds.value(i);
        if (int o = part.orientations.value(i))
            copy["Orientation"] = o;
        if (!part.overrides.contains(i))
            continue;
        auto &areas = copy["Exceptions"] = Tag::array();
        for (auto b : part.overrides.value(i)) {
            Tag area;
            area["Lo"] = vectorTag(b.lo);
            area["Hi"] = vectorTag(b.hi);
            areas.list.push_back(std::move(area));
        }
    }
}
void readPartFields(const Tag &entry, Part &part) {
    if (entry.at("UID").type)
        part.uid = entry.text("UID");
    part.basis = entry.value("Basis");
    if (entry.at("LocalPivot2").type)
        part.pivotTwice = vectorOf(entry.at("LocalPivot2"));
    const auto &copies = entry.at("Copies").list;
    for (int i = 0; i < part.copies.size(); ++i) {
        const auto &copy = copies.at(i);
        if (copy.at("UID").type)
            part.copyIds[i] = copy.text("UID");
        if (int o = copy.value("Orientation"))
            part.orientations[i] = o;
        const auto &areas = copy.at("Exceptions").list;
        if (areas.size() > 1024)
            fail("Too many protected regions in a copy");
        for (const auto &area : areas)
            part.overrides[i].append(Box(vectorOf(area.at("Lo")), vectorOf(area.at("Hi"))));
    }
}
