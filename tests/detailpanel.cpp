#include "detailpanel.h"
#include "assist.h"
#include "details.h"
#include "editor.h"
#include "phases.h"
#include "metadata.h"
#include "site.h"
#include "reconcile.h"
#include "revisions.h"
#include <QTest>

// Follow one commission from the untouched survey through an installed change.
// Keep this distinct from the 66-block asset and inventory fixture.
static void shopOrder(Editor &e, const Pattern &section, QDir dir) {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Shop order · " + name);
    };
    e.load(loadFile(":/trials/shop.strata"));
    auto &w = e.w;
    w.title = "Furnished Shop";
    w.description = "Two birch display bays in a surveyed timber shell. Compare the oak draft, inspect stock "
                    "with J, or print the two crew assignments.";
    auto survey = siteContext(w);
    auto original = metadata::snapshot(survey->terrain);
    check(!w.count && original.count == 404 && isProtected(survey.get(), {2, 60, 2}), "empty timber shell");
    const Pos west(1, 61, 2), east(10, 61, 2);
    Box bay(west, west + section.size - 1);
    section.stamp(w, west);
    w.put(west + Pos(0, 1, 4), block("lantern"));
    e.setSelection(bay);
    checkpoint(e, "Oak display bay", false);
    Box(west, west + Pos(5, 0, 4)).each([&](Pos p) { w.put(p, block("birch_planks")); });
    e.transform(Transform::Rotate);
    Pattern revised;
    revised.copy(w, *w.selection);
    revised.stamp(w, east);
    check(w.count == 68 && w.entities.list.size() == 8 && w.get(east) == block("birch_planks"),
          "revised timber, turned and duplicated the bay");
    e.setSelection({});
    e.v->layer(63, true);
    e.v->angle(-2.23f, .64f);
    e.v->ortho = true;
    e.v->grid = false;
    e.v->target = V3(8.5f, 62.5f, 5.f);
    e.v->distance = 28;
    e.v->camera();
    PhasePlan plan{{BuildPhase{"Fit out", "Carpenters", {w.bounds()}, PhaseScope::Blocks},
                    BuildPhase{"Furnish", "Merchants", {}, PhaseScope::Furnishings}}};
    setPhases(w, plan);
    checkpoint(e, "Two furnished bays", true);
    recordSurvey(w, original, original.bounds().lo);
    writeFile(w, dir.filePath("order.strata"), deliveryBounds(w));
    e.load(loadFile(dir.filePath("order.strata")));
    auto work = remainingWork(w);
    auto audit = auditPhases(work, readPhases(work));
    check(audit.ready(plan) && audit.tasks.size() == 20 && audit.assignedTasks.last() == 20,
          "approved crew assignments on reopening");
    QSaveFile csv(dir.filePath("order-crew.csv")), pdf(dir.filePath("order-crew.pdf"));
    auto bytes = workInventory(work);
    check(csv.open(QIODevice::WriteOnly) && csv.write(bytes) == bytes.size() && csv.commit() &&
              pdf.open(QIODevice::WriteOnly) && printPhases(pdf, w, plan) >= 3 && pdf.commit(),
          "shop construction sheets and manifest");
    auto baseline = projectBytes(w);
    for (QString ext : {"bp", "litematic"}) {
        e.load(loadProjectBytes(baseline));
        auto path = dir.filePath("order-install." + ext);
        auto bounds = deliveryBounds(work);
        writeFile(work, path, bounds);
        auto delivered = loadFile(path);
        Pattern paste;
        paste.copy(delivered, deliveryBounds(delivered));
        auto site = metadata::snapshot(original);
        paste.stamp(site, bounds.lo);
        check(site.count == 472 && site.entities.list.size() == 8 && !checkBuild(site, site.bounds()).count,
              "placement and supports in " + ext);
        original.visit(original.bounds(), [&](Pos p, Id) {
            check(metadata::sameCell(original, site, p), "saved shell and protected floor");
        });
        recordSurvey(w, site, original.bounds().lo);
        check(!reconcileSite(w).work, "install complete");
        agreeSurvey(w);
        auto display = std::ranges::find_if(w.entities.list,
                                            [](const Tag &obj) { return obj.text("text") == "Market"; });
        check(display != w.entities.list.end(), "display to revise");
        (*display)["text"] = QString("Bakery");
        checkpoint(e, "Bakery change order", true);
        recordSurvey(w, site, original.bounds().lo);
        auto review = reconcileSite(w);
        auto cell = std::ranges::find_if(review.cells, [](auto &row) { return row.change >= 0; });
        check(review.changes.size() == 1 && cell != review.cells.end() && !review.work,
              "one replacement, no duplicate paste");
        resolveSite(w, review, {int(cell - review.cells.begin())}, Decision::Repair);
        auto copy = correctedSurveyCopy(w);
        auto corrected = dir.filePath("order-corrected." + ext);
        writeFile(copy, corrected, deliveryBounds(copy));
        auto fresh = loadFile(corrected);
        check(fresh.entities.list.size() == 8 && fresh.count == 472, "preserve second bay");
        recordSurvey(w, fresh, original.bounds().lo);
        auto verified = reconcileSite(w);
        check(verified.changes.isEmpty() && !verified.work && !verified.counts[2] && !verified.counts[3] &&
                  !verified.counts[4],
              "no repeat work in " + ext);
        agreeSurvey(w);
    }
}

void detailPanelChecks(Editor &editor, World *fixture) {
    auto check = [](bool pass, const char *label) {
        if (!pass)
            fail(QString("Detail panel test failed: ") + label);
    };
    auto &w = editor.w;
    editor.load(World{});
    Box room{{0, 0, 0}, {5, 3, 4}};
    Box({}, {5, 0, 4}).each([&](Pos p) { w.put(p, block("oak_planks")); });
    w.put({1, 1, 1}, block("oak_sign"));
    w.put({2, 1, 1}, block("white_banner"));
    w.put({3, 1, 1}, block("chest"));
    auto use = [&](Pos p, auto fn, bool save = true) {
        editor.setSelection(Box(p, p));
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            seen = d->objectName() == "detailPanel";
            if (seen)
                fn(*d);
            if (save && seen)
                d->findChild<QPushButton *>("export")->click();
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        auto revision = w.revision;
        showDetailPanel(editor);
        check(seen && (save ? w.revision != revision : w.revision == revision), "apply dialog edit");
    };
    use({1, 1, 1}, [](QDialog &d) {
        d.findChild<QLineEdit *>("front_text0")->setText("West gate");
        d.findChild<QLineEdit *>("back_text0")->setText("Shop");
    });
    use({2, 1, 1}, [](QDialog &d) {
        d.findChild<QComboBox *>("pattern0")->setCurrentText("cross");
        d.findChild<QComboBox *>("dye0")->setCurrentText("blue");
    });
    use({3, 1, 1}, [](QDialog &d) {
        d.findChild<QLineEdit *>("item8")->setText("diamond");
        d.findChild<QSpinBox *>("count8")->setValue(12);
    });
    use({2, 1, 2}, [](QDialog &d) {
        d.findChild<QLineEdit *>("headItem")->setText("iron_helmet");
        d.findChild<QDoubleSpinBox *>("objectYaw")->setValue(45);
    });
    use({3, 1, 2}, [](QDialog &d) {
        auto box = d.findChild<QComboBox *>("detailObject");
        box->setCurrentIndex(box->findData(-2));
        d.findChild<QLineEdit *>("displayBlock")->setText("oak_stairs[facing=west]");
        d.findChild<QDoubleSpinBox *>("displayScale")->setValue(.5);
    });
    use({4, 1, 2}, [](QDialog &d) {
        auto box = d.findChild<QComboBox *>("detailObject");
        box->setCurrentIndex(box->findData(-3));
        d.findChild<QLineEdit *>("displayItem")->setText("apple");
    });
    use({5, 1, 2}, [](QDialog &d) {
        auto box = d.findChild<QComboBox *>("detailObject");
        box->setCurrentIndex(box->findData(-4));
        d.findChild<QPlainTextEdit *>("displayText")->setPlainText("Market");
    });
    check(w.entities.list.size() == 4 &&
              w.entities.list[0].at("equipment").at("head").text("id") == "minecraft:iron_helmet",
          "stand and display equipment");
    w.undo();
    check(w.entities.list.size() == 3, "undo furniture");
    w.undo(true);
    int dark = -1;
    auto analyze = [&](QDialog &d) {
        d.findChild<QTabWidget *>("detailTabs")->setCurrentIndex(2);
        d.findChild<QPushButton *>("analyzeLight")->click();
        dark = d.findChild<QListWidget *>("lightSpots")->count();
    };
    use({0, 0, 3}, analyze, false);
    check(dark == 1, "dark floor");
    w.put({-1, 1, 3}, block("torch"));
    use({0, 0, 3}, analyze, false);
    check(dark == 0, "light outside selection");
    w.put({-1, 1, 3}, 0);
    Pattern section;
    section.copy(w, room);
    editor.setSelection(room);
    editor.transform(Transform::Rotate);
    check(w.entities.list[0].at("Rotation").list[0] == Tag::real(135), "stand facing after turn");
    Pattern copy;
    copy.copy(w, *w.selection);
    copy.stamp(w, {10, 0, 0});
    PhasePlan phased{{BuildPhase{"Walls", "Crew A", {w.bounds()}, PhaseScope::Blocks}}};
    auto missing = auditPhases(w, phased);
    check(!missing.ready(phased) && missing.missingTasks == 20 && !missing.gaps, "unassigned furnishings");
    QByteArray sheets;
    QBuffer buffer(&sheets);
    buffer.open(QIODevice::WriteOnly);
    bool blocked = false;
    try {
        printPhases(buffer, w, phased);
    } catch (const std::exception &) {
        blocked = true;
    }
    check(blocked && sheets.isEmpty(), "no incomplete print");
    phased.rows.append({"Objects", "Crew B", {*w.selection}, PhaseScope::Furnishings});
    phased.rows.append({"Stock", "Crew C", {*w.selection}, PhaseScope::Furnishings});
    auto overlaps = auditPhases(w, phased);
    check(overlaps.repeatedTasks == 10 && overlaps.missingTasks == 10 && !overlaps.ready(phased),
          "repeated tasks are distinct from uncovered tasks");
    phased.rows.removeLast();
    phased.rows.last().areas.clear();
    auto full = auditPhases(w, phased);
    check(full.ready(phased) && full.assigned.first() == 66 && full.assignedTasks.last() == 20,
          "all 66 blocks and furnishing tasks");
    int stands = 0, diamonds = 0, helmets = 0;
    for (auto &task : full.tasks) {
        check(task.crew == "Crew B", "separate crew");
        stands += task.category == "Object";
        if (task.item == "minecraft:diamond")
            diamonds += task.quantity;
        if (task.item == "minecraft:iron_helmet")
            helmets += task.quantity;
    }
    check(stands == 8 && diamonds == 24 && helmets == 2 &&
              !full.crews["Crew A"].inventory.contains("minecraft:diamond"),
          "furnished counts");
    auto csv = crewInventory(full);
    check(csv.contains("West gate") && csv.contains("minecraft:cross") &&
              csv.contains("minecraft:iron_helmet") && csv.contains("minecraft:diamond") &&
              csv.contains("Market"),
          "detailed crew instructions");
    check(printPhases(buffer, w, phased) >= 3 && sheets.startsWith("%PDF"), "furnished PDF pages");
    auto assigned = w;
    setPhases(assigned, phased);
    check(readPhases(loadProjectBytes(projectBytes(assigned))) == phased, "saved scope");
    QTemporaryDir tmp;
    const auto output = qEnvironmentVariable("STRATA_SHOP_FIXTURES");
    QDir dir(output.isEmpty() ? tmp.path() : output);
    check(tmp.isValid() && dir.mkpath("."), "shop fixture folder");
    if (!output.isEmpty()) {
        auto save = [&](QString name, const QByteArray &data) {
            QSaveFile file(dir.filePath(name));
            check(file.open(QIODevice::WriteOnly) && file.write(data) == data.size() && file.commit(),
                  "shop handoff pack");
        };
        save("shop-crew.pdf", sheets);
        save("shop-crew.csv", csv);
        writeFile(assigned, dir.filePath("shop-crew.strata"), deliveryBounds(assigned));
        // The small export fixture has its own origin. Change only the second
        // bay and leave the first one for comparison in the Java readers.
        QJsonObject sign{{"op", "detail"}, {"at", QJsonArray{13, 1, 1}}, {"line", 1}, {"text", "East gate"}};
        QJsonObject stock{{"op", "detail"},
                          {"at", QJsonArray{13, 1, 3}},
                          {"slot", 8},
                          {"item", "diamond"},
                          {"quantity", 24}};
        const auto revised = assist::preview(w, {{"steps", QJsonArray{sign, stock}}});
        for (auto ext : {"bp", "litematic"})
            writeFile(revised.model, dir.filePath(QString("shop-revised.") + ext),
                      deliveryBounds(revised.model));
    }
    for (QString ext : {"bp", "litematic", "strata"}) {
        auto path = dir.filePath("shop." + ext);
        writeFile(w, path, deliveryBounds(w));
        auto loaded = loadFile(path);
        if (fixture && ext == "strata")
            *fixture = loaded;
        auto sign = loaded.tile({13, 1, 1}), banner = loaded.tile({13, 1, 2}),
             chest = loaded.tile({13, 1, 3});
        check(sign && sign->at("back_text").at("messages").list[0].str == "Shop", "sign text");
        check(banner && banner->at("patterns").list[0].text("color") == "blue", "banner layer");
        check(chest && chest->at("Items").list[0].value("count") == 12, "inventory");
        check(loaded.entities.list.size() == 8 &&
                  loaded.entities.list[0].at("UUID") != loaded.entities.list[4].at("UUID"),
              "furniture duplicated and exported");
    }
    if (!fixture)
        shopOrder(editor, section, dir);
    editor.load(World{});
}

void detailPanelChecks(Editor &editor) {
    detailPanelChecks(editor, nullptr);
}
