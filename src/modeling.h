#pragma once
#include "world.h"
struct Editor;
void showModeling(Editor &editor);

// Sparse ownership shared by editable paths and districts. Keep manual edits
// separate from prior generated cells, including explicit air on a survey.
namespace generated {
struct Cell {
    Id block = 0;
    bool clear = false;
    bool operator==(const Cell &) const = default;
};
struct EditCell {
    Cell before, after;
    Cell baseline(Id survey) const {
        // A newly surveyed version of a built design needs an explicit
        // removal when its former generated blocks are moved or retired.
        auto original = before;
        if (!original.block && survey && after.block && resolvedState(survey) == resolvedState(after.block))
            original.clear = true;
        return original;
    }
};

void store(Tag &record, const Map<EditCell> &owned, const QList<Id> &profile = {});
Map<EditCell> restore(const Tag &record, QList<Id> *profile = nullptr, int size = 0);
void write(World &w, const Map<Cell> &writes);
} // namespace generated
