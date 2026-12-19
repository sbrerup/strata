#include "parts.h"
#include "planning.h"

void viaductChecks() {
    auto w = viaduct();
    auto expect = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Suncrest Viaduct check failed: ") + why);
    };
    expect(!w.selection && !w.active && w.history.empty() && !w.revision, "clean start");
    validateParts(w.parts);
    expect(w.parts.size() == 4 && w.parts.first().copies.size() == 10, "source and ten linked bays");
    const auto bay = w.parts.first();
    expect(!bay.copies.contains({78, 0, -6}) && !compareCopies(w, bay, false).total(), "only gate detached");
    expect(!checkBuild(w, w.bounds()).count, "build checks");
    for (int x = 0; x < 156; ++x)
        for (int z = -2; z <= 2; ++z) {
            expect(w.get({x, 17, z}), "continuous deck");
            for (int y = 18; y <= 21; ++y)
                expect(!w.get({x, y, z}), "clear passage through gate");
        }
    for (int i = 0; i < 12; ++i)
        Box({13 * i + 4, 0, -4}, {13 * i + 8, 13, 4}).each([&](Pos p) {
            expect(!w.get(p), "arch clearance");
        });
    for (int y = 18; y <= 25; ++y)
        expect(w.get({86, y, 3}) == block("ladder[facing=north]") && w.get({86, y, 4}), "backed ladder");

    QTemporaryDir tmp;
    expect(tmp.isValid(), "temporary folder");
    auto path = tmp.filePath("suncrest.strata");
    writeFile(w, path, w.bounds());
    auto saved = loadFile(path);
    expect(saved.parts == w.parts && saved.count == w.count && saved.title == w.title, "saved viaduct");
    w.visit(w.bounds(), [&](Pos p, Id id) { expect(saved.get(p) == id, "native block roundtrip"); });

    saved.begin("Change bay light");
    saved.put({6, 20, 4}, block("soul_lantern"));
    expect(compareCopies(saved, bay, false).replaced == 10, "ten lights to change");
    updateCopies(saved, bay, false);
    saved.commit();
    expect(!compareCopies(saved, bay, false).total(), "updated copies");
    w.parts.at(1).source.each([&](Pos p) { expect(saved.get(p) == w.get(p), "untouched gatehouse"); });
}
