#pragma once
#include "world.h"

namespace metadata {
inline Tag point(Pos p) {
    Tag t;
    t["X"] = p.x;
    t["Y"] = p.y;
    t["Z"] = p.z;
    return t;
}
inline Pos point(const Tag &t) {
    for (auto axis : {"X", "Y", "Z"})
        if (t.at(axis).type != 3)
            fail("Invalid project coordinate");
    Pos p{t.value("X"), t.value("Y"), t.value("Z")};
    if (!legal(p))
        fail("Project coordinate outside limits");
    return p;
}
inline Tag box(Box b) {
    Tag t;
    t["Min"] = point(b.lo);
    t["Max"] = point(b.hi);
    return t;
}
inline Box box(const Tag &t) {
    return {point(t.at("Min")), point(t.at("Max"))};
}
inline Tag blob(QByteArray bytes) {
    Tag t = Tag::scalar(7);
    t.bytes = std::move(bytes);
    return t;
}
inline QString uid() {
    return QUuid::createUuid().toString(QUuid::WithoutBraces);
}
inline World snapshot(const World &w) {
    World copy;
    copy.title = w.title;
    copy.description = w.description;
    copy.author = w.author;
    copy.dataVersion = w.dataVersion;
    copy.chunks = w.chunks;
    copy.count = w.count;
    copy.parts = w.parts;
    copy.entities = w.entities;
    copy.intent = w.intent;
    copy.extensions = w.extensions;
    return copy;
}
inline bool sameCell(const World &a, const World &b, Pos p) {
    auto from = a.get(p), to = b.get(p);
    if (from != to && resolvedState(from) != resolvedState(to))
        return false;
    auto first = a.tile(p), second = b.tile(p);
    if (!first || !second)
        return first == second;
    if (*first == *second)
        return true;
    auto x = *first, y = *second;
    for (auto k : {"x", "y", "z"}) {
        x.fields.erase(k);
        y.fields.erase(k);
    }
    return x == y;
}
} // namespace metadata
