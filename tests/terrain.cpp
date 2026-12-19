#include "terrain.h"
#include "editor.h"
#include "site.h"
#include "planning.h"

void terrainChecks(Editor &e) {
    auto check = [](bool pass, QString message) {
        if (!pass)
            fail("Terrain check failed · " + message);
    };
    auto edit = [&](int mode, int biome, int amount, int target, int density, bool cancel = false) {
        bool seen = false;
        QString error;
        QTimer timer;
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            if (auto box = qobject_cast<QMessageBox *>(d); box && box->objectName() == "siteReview") {
                for (auto b : box->buttons())
                    if (b->text() == "Apply to proposal") {
                        b->click();
                        return;
                    }
            }
            if (d->objectName() != "terrainDialog") {
                error = d->windowTitle();
                d->reject();
                return;
            }
            seen = true;
            auto set = [&](QString name, int value) {
                d->findChild<QSpinBox *>("terrain" + name)->setValue(value);
            };
            d->findChild<QComboBox *>("terrainMode")->setCurrentIndex(mode);
            d->findChild<QComboBox *>("terrainBiome")->setCurrentIndex(biome);
            set("Amount", amount);
            set("Level", target);
            set("Density", density);
            d->findChild<QPushButton *>("terrainPreview")->click();
            auto apply = d->findChild<QPushButton *>("terrainApply");
            auto consent = d->findChild<QCheckBox *>("terrainReplace");
            if (consent->isVisible()) {
                if (apply->isEnabled())
                    error = "Excavation lacked consent";
                consent->click();
            }
            if (!apply->isEnabled())
                error = d->findChild<QLabel *>("terrainSummary")->text();
            if (cancel || !error.isEmpty())
                d->reject();
            else
                apply->click();
        });
        timer.start(1);
        showTerrainTools(e);
        check(seen && error.isEmpty(), error);
    };
    e.load(World{});
    e.v->resetPlanes();
    auto &w = e.w;
    const auto stone = block("stone"), grass = block("grass_block"), gold = block("gold_block");
    w.selection = Box({-7, 0, -7}, {7, 15, 7});
    w.put({0, 6, 1}, gold);
    w.put({8, 0, 0}, gold);
    edit(3, 0, 2, 4, 0, true);
    check(w.count == 2, "cancel terrain");
    edit(3, 0, 2, 4, 0);
    check(w.get({0, 4, 0}) == grass && w.get({0, 0, 0}) == stone && w.get({0, 6, 1}) == gold &&
              !w.get({0, 4, 1}) && w.get({8, 0, 0}) == gold,
          "flatten leaves occupied columns and surrounding area intact");
    edit(0, 0, 4, 4, 0);
    check(w.get({0, 8, 0}) == grass, "sculpt hill");
    edit(2, 0, 3, 4, 0);
    check(!w.get({0, 8, 0}) && w.get({0, 5, 0}), "smooth heights");
    edit(4, 0, 3, 0, 0);
    check(!w.get({7, 4, 0}) && w.get({7, 3, 0}) == grass, "terrace");
    edit(1, 0, 2, 0, 0);
    check(!w.get({0, 6, 0}), "carve valley");
    edit(7, 1, 1, 0, 0);
    check(w.get({7, 3, 0}) == block("sand") && w.get({7, 2, 0}) == block("sandstone") &&
              w.get({7, 0, 0}) == block("terracotta"),
          "geological layers");
    edit(8, 1, 1, 0, 100);
    auto inventory = planMaterials(w, w.bounds()).inventory;
    check(inventory.value("minecraft:cactus") > 0, "desert plants");
    w.undo();
    edit(5, 2, 2, 4, 0);
    check(w.get({0, 4, 0}) == block("water"), "river channel");
    w.undo();
    edit(6, 0, 3, 4, 0);
    check(w.get({-6, 4, 0}) == block("water") && w.get({6, 4, 0}) == grass, "coastline");
    w.undo();
    edit(3, 2, 2, 3, 100);
    check(planMaterials(w, w.bounds()).inventory.value("minecraft:spruce_log") > 0 &&
              !checkBuild(w, w.bounds()).count,
          "taiga planting");
    auto count = w.count;
    w.undo();
    w.undo(true);
    check(w.count == count, "terrain redo");
    World terrain, project;
    Box({0, 0, 0}, {6, 2, 6}).each([&](Pos p) { terrain.put(p, stone); });
    attachSite(project, terrain, {});
    protectSite(project, {{3, 0, 3}, {3, 2, 3}}, true);
    e.load(std::move(project));
    w.selection = Box({0, 0, 0}, {6, 3, 6});
    edit(3, 0, 2, 1, 0);
    check(w.intent.clears({1, 2, 1}) && !w.intent.clears({3, 2, 3}) && !w.get({3, 1, 3}),
          "protected site and excavation");
    w.undo();
    check(w.intent.empty() && !w.count, "undo survey terrain edit");
    e.load(World{});
}
