#include "world.h"
#include <iostream>
void stateChecks();
void componentChecks();
void intentChecks();
void planningChecks();
void partChecks();
void millChecks();
void mixChecks();
void radialChecks();
void layerChecks();
void formatGuardChecks();
void viaductChecks();

static void check(bool result, const char *name) {
    if (!result)
        fail(QString("Check failed: ") + name);
}
void compare(const World &w, const World &a) {
    check(w.count == a.count && w.title == a.title && w.dataVersion == a.dataVersion, "metadata and count");
    w.visit(w.bounds(), [&](Pos p, Id v) {
        check(a.get(p) == v, "state / position");
        check(bool(a.tile(p)) == bool(w.tile(p)), "block entity");
    });
}
int checks(QString source, QString out) {
    try {
        stateChecks();
        componentChecks();
        intentChecks();
        planningChecks();
        partChecks();
        millChecks();
        mixChecks();
        radialChecks();
        layerChecks();
        formatGuardChecks();
        viaductChecks();
        QTemporaryDir tmp;
        if (out.isEmpty())
            out = tmp.path();
        World w;
        Id stone = block("stone"), wood = block("oak_stairs[facing=north,half=bottom,shape=straight]");
        w.title = "Test 🌳";
        w.begin("fill");
        shape({Pos(-12), Pos(12)}, Tool::Box, false, [&](Pos p) { w.put(p, stone); });
        w.commit();
        check(w.count == 15625, "fill");
        w.begin("flood");
        flood(w, {}, wood);
        w.commit();
        w.undo();
        check(w.get({}) == stone, "undo");
        w.undo(true);
        check(w.get({}) == wood, "redo");
        w.begin("cancel");
        w.put({}, 0);
        w.cancel();
        check(w.count == 15625, "cancel");
        Pattern p;
        p.copy(w, w.bounds());
        p.transform(Transform::Rotate);
        check(properties(nameOf(p.blocks.at({})))["facing"] == "east", "rotate stairs");
        for (int i = 0; i < 30; i++)
            w.put(
                {i % 10, 0, i / 10},
                block(QString("note_block[note=%1,powered=%2]").arg(i % 25).arg(i >= 25 ? "true" : "false")));
        Tag t;
        t["id"] = QString("minecraft:chest");
        t["Items"] = Tag::array();
        w.put({-8, -2, 5}, block("chest"), &t);
        if (!source.isEmpty())
            w = loadFile(source);
        std::cout << w.count << " blocks, " << w.chunks.size() << " chunks, "
                  << dims(w.bounds().size()).toStdString() << ", " << w.entities.list.size() << " entities\n";
        for (auto ext : {".strata", ".bp", ".litematic"}) {
            auto path = out + "/check" + ext;
            writeFile(w, path, w.bounds());
            compare(w, loadFile(path));
            std::cout << ext << " verified\n";
        }
        // Two regions, one with all three corners reversed. The low corner
        // still indexes block zero, and entity positions use the region anchor.
        auto path = tmp.path() + "/reversed.litematic";
        World small;
        small.put({0, 0, 0}, stone);
        small.put({2, 1, 1}, wood);
        Tag entity;
        entity["id"] = QString("minecraft:pig");
        entity["Pos"] = Tag::array(6);
        entity["Pos"].list = {Tag::dbl(.5), Tag::dbl(0), Tag::dbl(.5)};
        small.entities.list.push_back(entity);
        small.intent.mark(small.bounds(), true, "Untitled");
        writeFile(small, path, small.bounds());
        QFile file(path);
        check(file.open(QIODevice::ReadOnly), "read test file");
        auto root = decode(gzipData(file.readAll(), false));
        file.close();
        auto &regions = root["Regions"];
        auto reverse = regions.at("Untitled");
        reverse["Position"]["x"] = -5;
        reverse["Position"]["y"] = 2;
        reverse["Position"]["z"] = 5;
        auto &size = reverse["Size"];
        size["x"] = -3;
        size["y"] = -2;
        size["z"] = -2;
        regions["Reversed"] = reverse;
        check(file.open(QIODevice::WriteOnly), "write test file");
        file.write(gzipData(encode(root), true));
        file.close();
        auto combined = loadFile(path);
        check(combined.count == 4 && combined.get({-7, 1, 4}) == stone && combined.get({-5, 2, 5}) == wood,
              "reversed and multiple regions");
        writeFile(combined, tmp.path() + "/sub.bp", small.bounds());
        auto sub = loadFile(tmp.path() + "/sub.bp");
        check(sub.count == 2 && sub.entities.list.size() == 1, "selection export");
        auto sparse = tmp.path() + "/empty.strata";
        writeFile(World{}, sparse, {});
        check(loadFile(sparse).count == 0, "empty project");
        w.put({12345, 4567, -10000}, stone);
        writeFile(w, out + "/sparse.litematic", w.bounds());
        compare(w, loadFile(out + "/sparse.litematic"));
        bool caught = false;
        try {
            decode(QByteArray::fromHex("0a00000900000a7fffffff"));
        } catch (...) {
            caught = true;
        }
        check(caught, "reject invalid NBT");
        std::cout << "checks passed\n";
        return 0;
    } catch (const std::exception &e) {
        std::cerr << e.what() << "\n";
        return 1;
    }
}
