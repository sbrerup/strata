#pragma once
#include "world.h"

// Each operation is run inside a World edit by the caller.
void writePartFields(Tag &entry, const Part &part);
void readPartFields(const Tag &entry, Part &part);
int composeOrientation(int after, int before);
Pos orientedLocal(Pos p, Pos size, int orientation);
Id orientedState(Id id, int orientation);
int sourcePart(const World &w, Box source);
Box selectionBounds(const World &w);
void validateParts(const QList<Part> &parts);
void moveParts(World &w, Box area, Pos offset);
Pos transformOffset(const World &w, Box area, Transform transform, int sourceIndex);
void transformParts(World &w, Box area, Transform transform, Pos translation = {});
struct StackLayout {
    Box extent;
    QList<Pos> copies;
};
StackLayout stackLayout(Box source, int direction, int count, int gap);
void stackCopies(World &w, Box source, int direction, int count, int gap, QString linkName = {});

struct PartChanges {
    int added = 0, replaced = 0, removed = 0, objects = 0;
    QList<int> perCopy;
    QList<Pos> sample;
    int total() const { return added + replaced + removed + objects; }
};
// Neighbor-dependent arms may differ between otherwise matching copies.
bool matchesCopyState(Id actual, Id expected, bool autoJoin = true);
PartChanges compareCopies(const World &w, const Part &part, bool autoJoin = true);
void updateCopies(World &w, const Part &part, bool autoJoin = true);
