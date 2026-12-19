#include "editor.h"
#include "site.h"
#include "parts.h"
#include "planning.h"
#include "details.h"
#include "detailpanel.h"
#include "metadata.h"
#include <iostream>

void siteChecks(Editor &e) {
    auto check = [](bool pass, QString reason) {
        if (!pass)
            fail("Site check failed · " + reason);
    };
    World terrain;
    terrain.title = "Survey at Y60";
    Id dirt = block("dirt");
    Box({0, 60, 0}, {155, 60, 12}).each([&](Pos p) { terrain.put(p, dirt); });
    Box({25, 61, 6}, {35, 61, 6}).each([&](Pos p) { terrain.put(p, dirt); });
    World w;
    attachSite(w, terrain, {0, 60, 0});
    auto site = siteContext(w);
    check(!w.count && site->terrain.count == 2039, "survey separated from design");
    World bridge = viaduct();
    QTemporaryDir tmp;
    auto file = tmp.filePath("bridge.strata");
    writeFile(bridge, file, bridge.bounds());
    e.load(std::move(w));
    e.open(file, true);
    auto &project = e.w;
    auto v = e.v;
    check(v->clipboard.parts.size() == 4 && v->includeParts, "project insertion retains links");
    check(v->visibleBlock({30, 61, 6}) == dirt && !project.get({30, 61, 6}), "visible terrain only");
    int prompts = 0;
    auto paste = [&](bool accept) {
        QTimer::singleShot(0, &e, [&, accept] {
            auto box = qobject_cast<QMessageBox *>(QApplication::activeModalWidget());
            if (!box)
                return;
            if (box->objectName() == "siteReview" && box->text().contains("2 existing"))
                ++prompts;
            for (auto button : box->buttons())
                if (accept && button->text() == "Apply to proposal") {
                    button->click();
                    return;
                }
            box->reject();
        });
        e.apply("Insert viaduct", [&] { v->clipboard.stamp(project, {0, 61, 0}); });
    };
    paste(false);
    check(prompts == 1 && !project.count && project.parts.isEmpty(), "decline two overlaps before placement");
    paste(true);
    check(
        prompts == 2 && project.parts ==
                            [&] {
                                auto temp = bridge;
                                moveParts(temp, selectionBounds(temp),
                                          Pos(0, 61, 0) - selectionBounds(bridge).lo);
                                return temp.parts;
                            }(),
        "accept anchored links");
    auto report = siteChanges(project, deliveryBounds(project));
    check(report.replacements == 2 && report.total() == 13344, "bridge changes only");
    auto design = loadProjectBytes(projectBytes(project));
    check(design.parts.size() == 4 && design.parts.first().copies.size() == 10 &&
              siteContext(design)->terrain.count == 2039,
          "reopen proposal with terrain");
    design.begin("Protect path");
    Pos locked{30, 61, 6};
    protectSite(design, {locked, locked}, true);
    validateSiteEdit(design);
    design.commit();
    design.begin("Protected change");
    design.put(locked, block("glass"));
    bool refused = false;
    try {
        validateSiteEdit(design);
    } catch (const std::exception &) {
        refused = true;
    }
    design.cancel();
    check(refused && !design.get(locked), "cannot alter protected terrain");
    design.begin("Revise and excavate");
    design.put({0, 79, 6}, block("gold_block"));
    design.intent.mark({{0, 60, 0}, {0, 60, 1}}, true);
    design.commit();
    design.undo();
    check(!design.intent.clears({0, 60, 0}), "undo excavation");
    design.undo(true);
    World package;
    auto changes = siteChanges(design, deliveryBounds(design), &package);
    check(changes.excavation == 2 && changes.blocked.isEmpty() && changes.replacements == 2,
          "review site changes");
    auto materials = planMaterials(package, deliveryBounds(package));
    check(!materials.blocks.contains("minecraft:dirt") && package.count == design.count,
          "unchanged dirt omitted");
    for (QString ext : {"bp", "litematic"}) {
        auto path = tmp.filePath("changes." + ext);
        writeFile(package, path, deliveryBounds(package));
        auto imported = loadFile(path);
        check(imported.count == package.count && clearCount(imported, deliveryBounds(imported)) == 2,
              "exact change coverage");
        auto applied = terrain;
        Pattern delta;
        auto area = deliveryBounds(imported);
        delta.copy(imported, area);
        delta.stamp(applied, area.lo);
        int untouched = 0;
        Box({25, 61, 6}, {35, 61, 6}).each([&](Pos p) { untouched += applied.get(p) == dirt; });
        check(untouched == 9 && applied.get(locked) == dirt, "nine unchanged strip cells");
        auto baseline = siteContext(design);
        Box({0, 60, 0}, {155, 102, 12}).each([&](Pos p) {
            if (applied.get(p) != siteBlock(design, baseline.get(), p))
                fail("Applied site mismatch at " + coords(p));
        });
    }
    World turned;
    attachSite(turned, terrain, {-99, 30, 0}, 1);
    check(siteContext(turned)->terrain.bounds().size() == Pos(13, 2, 156), "survey orientation and anchor");
    World ground, furniture;
    ground.put({}, dirt);
    ground.put({2, 0, 0}, dirt);
    attachSite(furniture, ground, {});
    Tag stand;
    stand["id"] = QString("minecraft:armor_stand");
    stand["Pos"] = Tag::array(6);
    stand["Pos"].list = {Tag::dbl(.5), Tag::dbl(1), Tag::dbl(.5)};
    stand["UUID"] = Tag::scalar(11);
    stand["UUID"].bytes = QUuid::createUuid().toRfc4122();
    furniture.entities.list.push_back(stand);
    auto area = deliveryBounds(furniture);
    auto only = siteChanges(furniture, area, &package);
    check(only.total() == 1 && only.entities == 1 && !package.count &&
              package.entities == furniture.entities && siteChanges(furniture, area).total() == 1,
          "furniture-only proposal is deliverable");
    for (QString ext : {"bp", "litematic"}) {
        auto path = tmp.filePath("stand." + ext);
        writeFile(package, path, deliveryBounds(package));
        auto imported = loadFile(path);
        check(!imported.count && imported.intent.empty() && imported.entities == package.entities,
              "entity-only site package leaves terrain untouched");
    }
    stand["UUID"].bytes = QUuid::createUuid().toRfc4122();
    ground.entities.list.push_back(stand);
    attachSite(furniture, ground, {});
    furniture.put({2, 1, 0}, dirt);
    auto same = siteChanges(furniture, deliveryBounds(furniture), &package);
    check(same.total() == 1 && same.same == 1 && package.count == 1 && package.entities.list.empty(),
          "surveyed stand with a new UUID excluded from changes");
    protectSite(furniture, area, true);
    validateSiteEdit(furniture);
    protectSite(furniture, area, false);
    furniture.entities.list.front()["Small"] = Tag::scalar(1, 1);
    auto different = siteChanges(furniture, area, &package);
    check(!different.blocked.empty() && !different.total() && package.entities.list.empty(),
          "furniture replacement never appends a duplicate");
    furniture.entities.list.clear();
    auto rejected = [&] {
        try {
            validateSiteEdit(furniture);
        } catch (const std::exception &) {
            return true;
        }
        return false;
    };
    furniture.put({0, 2, 0}, dirt);
    check(siteChanges(furniture, deliveryBounds(furniture)).blocked.contains(Pos(0, 2, 0)) && rejected(),
          "stand occupies both body cells");
    furniture.put({0, 2, 0}, 0);
    furniture.intent.mark({{}, {}}, true);
    auto blocked = siteChanges(furniture, deliveryBounds(furniture), &package);
    check(blocked.blocked.contains(Pos(0)) && package.intent.empty() && rejected(),
          "cannot excavate beneath a surveyed armor stand");
    ground.entities.list.clear();
    ground.put({0, 1, 0}, block("lantern"));
    attachSite(furniture, ground, {});
    check(rejected(), "retained survey lantern needs its floor");

    for (QString name : {"item_frame", "glow_item_frame", "painting"}) {
        bool painting = name == "painting";
        Tag object;
        object["id"] = "minecraft:" + name;
        object[painting ? "facing" : "Facing"] = Tag::scalar(1, 2);
        object["block_pos"] = Tag::array(3);
        object["block_pos"].list = {15, 15, 15};
        if (painting)
            object["variant"] = QString("minecraft:match");
        auto p = *entityCell(object), q = *entitySupport(object);
        check(q == Pos(15, 15, 16), "Java wall attachment direction");
        World wall, room;
        entityFootprint(object).each([&](Pos cell) { wall.put(cell + dirs[4], dirt); });
        wall.entities.list.push_back(object);
        attachSite(room, wall, deliveryBounds(wall).lo);
        protectSite(room, {p, p}, true);
        if (painting)
            q += Pos(-1, 1, 0);
        e.load(std::move(room));
        project.begin("Excavate backing");
        project.intent.mark({q, q}, true);
        bool located = false;
        QTimer::singleShot(0, &e, [&] {
            if (auto box = qobject_cast<QMessageBox *>(QApplication::activeModalWidget())) {
                located = box->objectName() == "siteSupportReview" && e.v->peerCells.contains(p) &&
                          e.v->peerClashes.contains(q);
                box->reject();
            }
        });
        check(!reviewSiteEdit(e) && located, "highlight attachment and support at edit time");
        check(siteChanges(project, {q, q}, &package).blocked.contains(q) && package.intent.empty(),
              "block backing removal in selection-only changes");
        bool stopped = false;
        World unsafe;
        unsafe.intent = project.intent;
        try {
            validateSurveySupports(wall, unsafe, {Box(p, p)});
        } catch (const SupportFailure &problem) {
            stopped = problem.detail == p && problem.edit == q;
        }
        check(stopped, "full change package audit checks external attachment");
        project.cancel();
    }

    World floor, shop;
    const Pos chest(0, 0, 0);
    auto inventory = [](int n) {
        Tag tile, stack;
        tile["id"] = QString("minecraft:chest");
        stack["id"] = QString("minecraft:diamond");
        stack["count"] = n;
        stack["Slot"] = 0;
        tile["Items"] = Tag::array();
        tile["Items"].list.push_back(stack);
        return tile;
    };
    auto four = inventory(4), eight = inventory(8);
    auto boxId = block("chest");
    floor.put(chest, boxId, &four);
    Box({1, 0, 0}, {400, 0, 0}).each([&](Pos p) { floor.put(p, dirt); });
    attachSite(shop, floor, {});
    e.load(std::move(shop));
    int reviews = 0;
    bool inspected = false, grouped = false, framed = false, details = false;
    QTimer answer;
    QObject::connect(&answer, &QTimer::timeout, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (d->objectName() == "siteLocations") {
            auto view = d->findChild<QTableView *>("siteLocationsTable");
            auto areas = d->findChild<QComboBox *>("siteArea");
            auto operations = d->findChild<QComboBox *>("siteOperation");
            inspected = view->model()->rowCount() == 400;
            auto last = view->model()->index(399, 0);
            view->setCurrentIndex(last);
            d->findChild<QPushButton *>("siteFrameLocation")->click();
            framed = project.selection && coords(project.selection->lo, ", ") == last.data().toString();
            grouped = areas->count() > 2 && operations->count() == 3;
            operations->setCurrentIndex(1);
            grouped &= view->model()->rowCount() == 200;
            d->reject();
            return;
        }
        auto box = qobject_cast<QMessageBox *>(d);
        if (!box || box->objectName() != "siteReview") {
            d->reject();
            return;
        }
        bool inspect = box->text().contains("400 existing") && !inspected;
        if (!inspect)
            ++reviews;
        details |=
            box->informativeText().contains("4 × diamond") && box->informativeText().contains("8 × diamond");
        for (auto button : box->buttons())
            if (button->text() == (inspect ? "Inspect locations…" : "Apply to proposal")) {
                button->click();
                return;
            }
        box->reject();
    });
    bool diff = false;
    QTimer::singleShot(0, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (d->objectName() == "detailPanel") {
            if (auto count = d->findChild<QSpinBox *>("count0")) {
                count->setValue(8);
                auto text = d->findChild<QPlainTextEdit *>("detailChanges")->toPlainText();
                diff = text.contains("Slot 0") && text.contains("4  →  8");
                answer.start(1);
                d->findChild<QPushButton *>("export")->click();
            }
        }
        if (d->isVisible())
            d->reject();
    });
    showDetailPanel(e, -1, chest);
    check(diff, "surveyed chest shows old and new slot count");
    e.apply("Pave same section", [&] { project.put({1, 1, 0}, dirt); });
    check(details && reviews == 1, "review inventory diff once across unrelated edits in the same section");
    World expected;
    expected.put(chest, boxId, &eight);
    check(metadata::sameCell(project, expected, chest), "preserve all surveyed chest details except count");
    e.apply("Revise floor", [&] {
        Box({1, 0, 0}, {200, 0, 0}).each([&](Pos p) { project.put(p, block("stone")); });
        project.intent.mark({{201, 0, 0}, {400, 0, 0}}, true);
    });
    answer.stop();
    check(reviews == 2 && inspected && grouped && framed && !project.selection,
          "review all 400 changes, group by area and operation, frame last and restore selection");
    check(siteChanges(project, deliveryBounds(project)).conflicts.size() == 401, "no overlap truncation");

    if (qEnvironmentVariableIsSet("STRATA_SITE_BENCHMARK")) {
        World large, design;
        Box({}, {511, 31, 511}).each([&](Pos p) { large.put(p, dirt); });
        attachSite(design, large, {});
        check(siteContext(design)->terrain.count == 8388608, "eight-million-cell survey");
        auto measure = [&](World data, const char *label) {
            e.load(std::move(data));
            auto start = project.count;
            auto bounds = siteContext(project)->terrain.bounds();
            auto y = std::max(bounds.hi.y, project.bounds().hi.y) + 1;
            QList<qint64> times;
            for (int i = 0; i < 38; ++i) {
                QElapsedTimer clock;
                clock.start();
                project.begin("Pave");
                project.put({bounds.lo.x + 16 + i, y, bounds.lo.z + 12}, dirt);
                e.finishEdit();
                auto elapsed = clock.nsecsElapsed();
                if (i >= 3)
                    times << elapsed;
                check(project.count == start + i + 1, "incremental edit accepted");
                validateSiteEdit(project);
            }
            std::sort(times.begin(), times.end());
            std::cout << label << ", 35 commits, median " << times.at(17) / 1e6 << " ms\n";
        };
        measure(std::move(design), "8,388,608 surveyed blocks");
        measure(loadFile(":/trials/waterfront.strata"), "Waterfront");
    }
    e.load(World{});
}
