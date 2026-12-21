#include "editor.h"
#include "parts.h"
#include "planning.h"
#include "layers.h"
#include <iostream>

namespace {
void check(bool pass, const QString &label) {
    if (!pass)
        fail("Editor check failed: " + label);
}

// Drive the real dialogs without changing desktop settings or opening a saved project.
template <typename Show, typename Use> void dialog(QString name, Show show, Use use) {
    bool seen = false;
    QTimer timer;
    timer.setSingleShot(true);
    QObject::connect(&timer, &QTimer::timeout, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (d->objectName() != name) {
            d->reject();
            return;
        }
        seen = true;
        use(*d);
    });
    timer.start(0);
    show();
    check(seen, name);
}
} // namespace

void workflowChecks(Editor &e, QString destination) {
    e.load(World{});
    auto &w = e.w;
    auto v = e.v;
    v->radius = 0;
    v->mirrorX = v->mirrorZ = false;
    v->pairBlocks = true;
    w.title = "Gabled Cottage";
    w.description = "Select Roof profile in Parts. Change the stair material in the source, then review the "
                    "eight linked copies.";
    dialog(
        "boundsDialog", [&] { e.showSelection(); },
        [](QDialog &d) {
            d.findChild<QSpinBox *>("sizeX")->setValue(9);
            d.findChild<QSpinBox *>("sizeY")->setValue(5);
            d.findChild<QSpinBox *>("sizeZ")->setValue(7);
            d.accept();
        });
    e.use(block("stone_bricks"));
    e.selectionOp(4);
    check(w.count == 210 && w.bounds().size() == Pos(9, 5, 7), "precise shell");
    v->layer(1, true);
    auto revision = w.revision;
    dialog("hiddenEditDialog", [&] { e.selectionOp(2); }, [](QDialog &d) { d.reject(); });
    check(w.count == 210 && w.revision == revision && v->cut && !w.active, "cancel a hidden deletion");
    v->layer(1, false);
    e.setSelection(Box({4, 1, 6}, {4, 2, 6}));
    e.selectionOp(2);
    for (int x : {1, 6}) {
        e.setSelection(Box({x, 2, 6}, {x + 1, 3, 6}));
        e.use(block("glass"));
        e.selectionOp(3);
    }
    e.setSelection({});
    e.chooseTool(Tool::Build);
    e.use(block("oak_door"));
    e.apply("Door", [&] { v->applyBrush({4, 1, 6}); });
    check(w.count == 210 && planMaterials(w, w.bounds()).inventory.value("minecraft:oak_door") == 1,
          "one door item, two cells");

    e.use(block("oak_stairs"));
    e.apply("Roof slope", [&] {
        for (int z = 6; z >= 4; --z)
            v->applyBrush({0, 11 - z, z});
    });
    e.transform(Transform::Rotate);
    e.transform(Transform::Rotate);
    e.apply("Roof slope", [&] {
        for (int z = 0; z < 3; ++z)
            v->applyBrush({0, 5 + z, z});
    });
    e.use(block("oak_slab"));
    e.apply("Ridge", [&] { v->applyBrush({0, 8, 3}); });
    e.setSelection(Box({0, 5, 0}, {0, 8, 6}));
    dialog(
        "stackDialog", [&] { e.stack(true); },
        [](QDialog &d) {
            d.findChildren<QSpinBox *>().first()->setValue(8);
            d.findChild<QLineEdit *>("sourceName")->setText("Roof profile");
            d.accept();
        });
    check(w.count == 273 && w.parts.size() == 1 && w.parts.first().name == "Roof profile" &&
              w.parts.first().copies.size() == 8,
          "linked roof profiles");
    check(e.sidebarPages->currentIndex() == 1 && w.selection == w.parts.first().source, "source selected");
    e.showParts(false);
    e.use(block("spruce_stairs"));
    dialog(
        "replaceDialog", [&] { e.replace(); },
        [](QDialog &d) {
            auto box = d.findChild<QComboBox *>();
            box->setCurrentIndex(box->findText("minecraft:oak_stairs", Qt::MatchStartsWith));
            d.findChild<QCheckBox *>()->setChecked(true);
            d.accept();
        });
    auto changed = compareCopies(w, w.parts.first());
    check(changed.replaced == 48 && changed.total() == 48, "review updates without changing the copies");
    e.showParts();
    dialog(
        "",
        [&] {
            for (auto button : e.sidebarPages->currentWidget()->findChildren<QPushButton *>())
                if (button->text() == "Review updates…")
                    button->click();
        },
        [](QDialog &d) {
            auto box = qobject_cast<QMessageBox *>(&d);
            if (box)
                for (auto button : box->buttons())
                    if (box->buttonRole(button) == QMessageBox::AcceptRole) {
                        button->click();
                        return;
                    }
            d.reject();
        });
    check(!compareCopies(w, w.parts.first()).total(), "apply all eight updates");
    e.setSelection(w.bounds());
    e.transform(Transform::Rotate);
    check(w.bounds().size() == Pos(7, 9, 9) && w.count == 273 && !compareCopies(w, w.parts.first()).total(),
          "turn the entire building with linked metadata");
    for (int z = 0; z < 9; ++z)
        for (int x : {0, 1, 2, 4, 5, 6}) {
            auto id = w.get({x, 5 + std::min(x, 6 - x), z});
            check(base(nameOf(id)) == "minecraft:spruce_stairs" &&
                      stateDefaults(id).value("facing") == (x < 3 ? "east" : "west"),
                  "roof orientation");
        }
    check(!checkBuild(w, w.bounds()).count, "cottage preflight");
    QImage thumbnail;
    if (v->isValid()) {
        v->angle(-1.f, .42f);
        v->fit(false);
        thumbnail = v->renderImage();
        check(!thumbnail.isNull(), "cottage export image");
    }
    for (auto ext : {"strata", "litematic", "bp"})
        writeFile(w, QDir(destination).filePath(QString("cottage.") + ext), w.bounds(), thumbnail);
    auto embedded = loadFile(":/examples/Gabled Cottage.strata");
    check(embedded.parts.size() == 1, "embedded part");
    check(w.parts[0].basis == 1, "source turn recorded");
    embedded.parts[0].uid = w.parts[0].uid; // The generated test project has an independent identity.
    check(embedded.count == w.count && embedded.parts == w.parts, "embedded example matches edited roof");
    w.visit(w.bounds(), [&](Pos p, Id id) { check(embedded.get(p) == id, "embedded state"); });
    bool correct = false;
    dialog(
        "materialsDialog", [&] { e.showMaterials(); },
        [&](QDialog &d) {
            auto t = d.findChild<QTableWidget *>("materialsTable");
            auto cells = t->findItems("Oak Door", Qt::MatchExactly);
            correct = cells.size() == 1 && t->item(cells.first()->row(), 1)->text() == "1";
            d.findChild<QComboBox *>("materialsMode")->setCurrentIndex(1);
            cells = t->findItems("Oak Door", Qt::MatchExactly);
            correct = correct && cells.size() == 1 && t->item(cells.first()->row(), 1)->text() == "2";
            d.accept();
        });
    check(correct, "inventory and occupied cells are distinct");
    const auto selection = w.selection;
    auto index = indexLayers(w, w.bounds());
    auto sheet = readLayer(w, w.bounds(), 5, index);
    sheet.showBelow(w, true);
    check(sheet.belowAt(3, 3) == block("stone_bricks") && !sheet.belowAt(0, 0),
          "roof footprint below open cells");
    check(sheet.count == 18 && layerImage(sheet, index, w.title).save(QDir(destination).filePath("roof.png")),
          "export labeled construction layer");
    dialog(
        "layerDialog", [&] { showLayerPlan(e); },
        [&](QDialog &d) {
            d.findChild<QCheckBox *>("layerBelow")->click();
            d.findChild<QComboBox *>("layerChoice")->setCurrentIndex(5);
            auto jump = d.findChild<QPushButton *>("layerJump");
            if (jump->isEnabled())
                jump->click();
            else
                d.reject();
        });
    check(w.selection == selection && v->cut && v->ortho && v->depth() == 5 && v->planeAxis == 1,
          "jump from the guide to the matching editing plane");
    v->layer(0, false);
    e.setSelection({});
    Pos missing{10, 10, 10};
    w.put(missing, block("lantern"));
    dialog(
        "checksDialog", [&] { showBuildChecks(e); },
        [&](QDialog &d) {
            auto table = d.findChild<QTableWidget *>("checksTable");
            table->selectRow(0);
            auto jump = d.findChild<QPushButton *>("jumpToIssue");
            if (jump->isEnabled())
                jump->click();
            else
                d.reject();
        });
    check(w.selection == Box(missing, missing), "jump to an unsupported detail");
    e.load(World{});
    Tag chest;
    chest["id"] = QString("minecraft:chest");
    chest["CustomName"] = QString("Keep me");
    w.put({}, block("chest"), &chest);
    e.chooseTool(Tool::Paint);
    e.use(block("chest[facing=east]"));
    e.apply("Paint", [&] { v->applyBrush({}); });
    check(w.tile({}) && w.tile({})->text("CustomName") == "Keep me" &&
              stateDefaults(w.get({})).value("facing") == "east",
          "paint retains block entity data");
    std::cout << "Cottage workflow passed: 273 blocks, all 54 stairs face correctly\n";
}

void placementChecks(Editor &);
void strokeChecks(Editor &);
void styleChecks(Editor &);
void districtChecks(Editor &);
void reconciliationChecks(Editor &);
void teamChecks(Editor &);
void rebuildChecks(Editor &);
void terrainChecks(Editor &);
void alternativeChecks(Editor &);
void trialSites();
void pasteChecks(Editor &);
void detailChecks(Editor &);
void architectureChecks(Editor &);
void phaseChecks(Editor &);
void revisionChecks(Editor &);
void siteChecks(Editor &);
void modelingChecks(Editor &);
void detailPanelChecks(Editor &);
void inspectorChecks(Editor &);
void editorSafetyChecks(Editor &);
void recoveryChecks(Editor &);
void testPlayer();
void testBuildPlacement();
void testBuildInventory(Editor &);
void testPlay(Editor &);
void paletteChecks(Editor &);
void assistGenerationChecks();
void assistPlannerChecks(Editor &);
void assistCoreChecks();
void assistUiChecks(Editor &);
int editorChecks() {
    try {
        Editor e(true);
        testPlayer();
        testBuildPlacement();
        testBuildInventory(e);
        testPlay(e);
        assistGenerationChecks();
        assistPlannerChecks(e);
        assistCoreChecks();
        assistUiChecks(e);
        placementChecks(e);
        strokeChecks(e);
        detailChecks(e);
        pasteChecks(e);
        trialSites();
        alternativeChecks(e);
        terrainChecks(e);
        rebuildChecks(e);
        teamChecks(e);
        reconciliationChecks(e);
        districtChecks(e);
        styleChecks(e);
        architectureChecks(e);
        revisionChecks(e);
        phaseChecks(e);
        detailPanelChecks(e);
        inspectorChecks(e);
        siteChecks(e);
        modelingChecks(e);
        editorSafetyChecks(e);
        recoveryChecks(e);
        paletteChecks(e);
        QTemporaryDir dir;
        check(dir.isValid(), "temporary directory");
        workflowChecks(e, dir.path());
        return 0;
    } catch (const std::exception &err) {
        std::cerr << err.what() << std::endl;
        return 1;
    }
}
