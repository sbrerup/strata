#include "editor.h"
#include "revisions.h"
#include <iostream>

// Automated UI-path replay. The existing example supplies the reference
// geometry. This measures tool fidelity and command count, never human speed.
void rebuildChecks(Editor &e) {
    auto reference = sample();
    e.load(reference);
    auto v = e.v;
    QScopedValueRollback join(v->connectBlocks, false), pair(v->pairBlocks, false);
    QScopedValueRollback thickness(v->heightBlocks, 1);
    QScopedValueRollback shell(v->hollow, false);
    auto roof = reference.parts.last().source, site = reference.parts.first().source;
    for (auto b : {roof, site}) {
        e.setSelection(b);
        e.selectionOp(2);
        int commands = 0, single = 0;
        e.chooseTool(Tool::Box);
        // Group contiguous face rectangles on each layer. Do not copy any
        // block buffers, saved regions, imported models or project history.
        Set placed;
        b.each([&](Pos p) {
            Id id = reference.get(p);
            if (!id || placed.contains(p))
                return;
            auto same = [&](Pos q) { return b.has(q) && !placed.contains(q) && reference.get(q) == id; };
            auto last = p;
            while (same(last + dirs[0]))
                ++last.x;
            while (last.z < b.hi.z) {
                bool match = true;
                for (int x = p.x; x <= last.x; x++)
                    match &= same({x, p.y, last.z + 1});
                if (!match)
                    break;
                ++last.z;
            }
            Box(p, last).each([&](Pos q) { placed.insert(q); });
            if (p == last)
                ++single;
            ++commands;
            e.use(id, false);
            v->anchor = p;
            v->focus = last;
            v->finishShape();
        });
        auto diff = compareDesigns(reference, e.w);
        if (diff.added || diff.removed || diff.updated)
            fail("Mill rebuild mismatch   " + diff.summary());
        std::cout << "Mill " << (b == roof ? "tower roof" : "site and pond") << " replay   " << commands
                  << " box commands including " << single << " single blocks, zero post-replay repairs\n";
    }
    e.load({});
}
