#include "architecture.h"
#include "alternatives.h"
#include "metadata.h"
#include "modeling.h"
#include "editor.h"
#include "parts.h"
#include "planning.h"
#include "radial.h"
#include "revisions.h"
void architectureChecks(Editor &e) {
    auto check = [](bool pass, QString reason) {
        if (!pass)
            fail("Architecture check failed · " + reason);
    };
    World cottage;
    Box b({0, 0, 0}, {10, 5, 6});
    auto timber = block("spruce_planks"), glass = block("glass"), step = block("oak_stairs[facing=north]"),
         roof = block("deepslate_tiles");
    b.each([&](Pos p) {
        if (p.y == 0)
            cottage.put(p, timber);
        if (p.z == 0 && p.y > 0 && p.y < 4)
            cottage.put(p, p.x % 3 == 0 && p.y == 2 ? glass : timber);
        if (p.y == 4 + (p.z > 1 && p.z < 5))
            cottage.put(p, roof);
    });
    cottage.put({1, 1, 0}, block("oak_door[half=lower]"));
    cottage.put({1, 2, 0}, block("oak_door[half=upper]"));
    cottage.put({9, 1, 2}, step);
    Tag storage;
    storage["id"] = QString("minecraft:chest");
    storage["CustomName"] = QString("Key chest");
    cottage.put({9, 1, 4}, block("chest"), &storage);
    cottage.parts.append({"Roof", Box({0, 4, 0}, {10, 5, 6}), {}});
    e.load(std::move(cottage));
    e.setSelection(b);
    bool applied = false;
    QTimer::singleShot(e.v->isValid() ? 180 : 0, &e, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d || d->objectName() != "dimensionDialog")
            return;
        d->findChild<QSpinBox *>("fixedStart")->setValue(3);
        d->findChild<QSpinBox *>("fixedEnd")->setValue(4);
        d->findChild<QSpinBox *>("bayWidth")->setValue(4);
        d->findChild<QSpinBox *>("spanLength")->setValue(19);
        if (e.v->isValid()) {
            auto preview = d->findChild<QOpenGLWidget *>();
            if (!preview || !preview->isValid() || !preview->grabFramebuffer().save("build/resize.png")) {
                d->reject();
                return;
            }
        }
        auto ok = d->findChild<QDialogButtonBox *>()->button(QDialogButtonBox::Ok);
        if (!ok->isEnabled()) {
            d->reject();
            return;
        }
        applied = true;
        ok->click();
    });
    showArchitecture(e);
    auto &w = e.w;
    check(applied && w.bounds().size() == Pos(19, 6, 7), "resize cottage through the editor");
    check(w.get({17, 1, 2}) == step && w.tile({17, 1, 4}) && *w.tile({17, 1, 4}) == storage &&
              w.get({1, 1, 0}) == block("oak_door[half=lower]"),
          "fixed staircase, chest, entrance");
    check(w.parts.first().source.size().x == 19 && w.parts.size() == 2, "nested roof follows span");
    w.undo();
    check(w.bounds().size().x == 11, "undo resize");
    w.undo(true);
    auto reopened = loadProjectBytes(projectBytes(w));
    check(reopened.parts == w.parts && reopened.extensions == w.extensions, "span rules reopened");
    World terminal;
    Box station({0, 0, 0}, {10, 4, 3});
    station.each([&](Pos p) {
        if (p.y == 0 || p.y == 4)
            terminal.put(p, timber);
        else if (p.z == 0 && p.x >= 1 && p.x <= 9 && (p.x - 1) % 3 == 0)
            terminal.put(p, glass);
        else if (p.x == 0 || p.x == 10)
            terminal.put(p, roof);
    });
    auto widened = resizeDesign(terminal, {station, 0, 1, 1, 3, 38});
    check(widened.bays == 12 && widened.model.bounds().size().x == 38 &&
              widened.model.get({37, 3, 0}) == roof,
          "station end bays");
    check(planMaterials(widened.model, widened.area).blocks.value("minecraft:glass") == 36,
          "12 bays of three panes");
    QTemporaryDir tmp;
    for (QString ext : {"bp", "litematic"}) {
        auto path = tmp.filePath("station." + ext);
        writeFile(widened.model, path, widened.area);
        auto saved = loadFile(path);
        check(saved.bounds() == widened.area && !compareDesigns(widened.model, saved).updated,
              "station delivery");
    }
    auto raised = resizeDesign(reopened, {reopened.parts.first().source, 1, 0, 0, 1, 3, ResizeMode::Roof});
    check(raised.model.bounds().size() == Pos(19, 7, 7) && raised.model.get({0, 4, 0}) == roof &&
              raised.model.get({0, 6, 3}) == roof,
          "roof pitch and overhang");

    auto verify = [&](const World &expected, const World &actual, bool native) {
        auto diff = compareDesigns(expected, actual);
        check(!diff.added && !diff.removed && !diff.updated && !diff.changedIntent && !diff.objects &&
                  (!native || !diff.parts),
              diff.summary());
    };
    auto replay = [&](const World &before, const World &after, QString name) {
        w.undo();
        verify(before, w, true);
        w.undo(true);
        verify(after, w, true);
        verify(after, loadProjectBytes(projectBytes(w)), true);
        for (QString ext : {"bp", "litematic"}) {
            auto path = tmp.filePath(name + "." + ext);
            writeFile(w, path, deliveryBounds(w));
            verify(after, loadFile(path), false);
        }
    };

    auto bridge = loadFile(":/examples/Suncrest Viaduct.strata");
    const auto &road = bridge.parts.last().source;
    auto deck = resizeDesign(bridge, {road, 2, 5, 5, 1, 13});
    check(deck.linkedRegions.size() == 11 && deck.model.parts.first() == bridge.parts.first() &&
              !compareCopies(deck.model, deck.model.parts.first()).total(),
          "all ten Suncrest links and source");
    check(deck.area == Box({0, 16, -6}, {155, 20, 6}) && deck.model.parts.last().source == deck.area,
          "centered road and parapet span");
    bridge.bounds().each([&](Pos p) {
        if (p.y < 16 || p.y > 20 || bridge.parts[1].source.has(p))
            check(bridge.get(p) == deck.model.get(p), "independent gate, spire and piers preserved");
        else if (p.y == 17 && std::abs(p.z) <= 2)
            check(deck.model.get(p) == block("polished_andesite"), "two new road lanes");
    });
    check(!checkBuild(deck.model, deck.model.bounds()).count, "road and retained lantern supports");
    e.load(bridge);
    e.setSelection(road);
    bool linkedUI = false;
    QTimer::singleShot(0, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d || d->objectName() != "dimensionDialog")
            return;
        d->findChild<QComboBox *>("resizeAxis")->setCurrentIndex(2);
        d->findChild<QSpinBox *>("spanLength")->setValue(13);
        auto ok = d->findChild<QDialogButtonBox *>()->button(QDialogButtonBox::Ok);
        linkedUI = ok->isEnabled() && !d->findChild<QCheckBox *>("detachCopies")->isChecked() &&
                   d->findChild<QLabel *>("dimensionInfo")->text().contains("11 linked");
        if (linkedUI)
            ok->click();
        else
            d->reject();
    });
    showArchitecture(e);
    check(linkedUI, "linked resize preview in the architecture dialog");
    replay(bridge, deck.model, "suncrest");

    auto house = loadFile(":/examples/Gabled Cottage.strata");
    auto expanded = resizeDesign(house, {house.bounds(), 2, 2, 2, 1, 17});
    const auto &profile = expanded.model.parts.first();
    check(expanded.model.bounds().size() == Pos(7, 9, 17) && profile.uid == house.parts.first().uid &&
              profile.copies.size() == 16 && !compareCopies(expanded.model, profile).total(),
          "cottage keeps eight roof links and adds eight new profiles");
    e.load(house);
    e.apply("Extend linked cottage", [&] { adoptGeometry(w, expanded.model); });
    replay(house, expanded.model, "cottage");
    auto &profileWithOverride = house.parts.first();
    profileWithOverride.copyIds[1] = QUuid::createUuid().toString(QUuid::WithoutBraces);
    profileWithOverride.overrides[1].append(Box({}, {}));
    house.put(profileWithOverride.copies[1], block("gold_block"));
    auto overridden = resizeDesign(house, {house.bounds(), 2, 2, 2, 1, 17});
    const auto &stable = overridden.model.parts.first();
    check(stable.copyIds == profileWithOverride.copyIds &&
              stable.overrides == profileWithOverride.overrides &&
              overridden.model.get(stable.copies[1]) == block("gold_block") &&
              !compareCopies(overridden.model, stable).total(),
          "do not duplicate a local roof exception");

    auto court = loadFile(":/trials/courtyard.strata");
    auto survey = siteContext(court);
    Box wing({28, 64, 22}, {35, 67, 24});
    wing.each([&](Pos p) { court.put(p, timber); });
    Pos pane(30, 66, 23);
    court.put(pane, glass);
    RadialOptions wings{wing, {46, 0, 46}};
    wings.linked = true;
    radialPlan(court, wings).stamp(court);
    auto &four = court.parts.first();
    Pos custom = four.copies.first();
    four.overrides[0].append(Box({}, {}));
    court.put(custom, block("gold_block"));
    // Start from a rotated occurrence, then widen towards the next local X.
    auto at = [&](int i, Pos p) {
        return four.occurrence(i).lo + orientedLocal(p - wing.lo, wing.size(), four.orientations.value(i));
    };
    Pos selected = at(0, pane);
    auto windows = resizeDesign(court, {{selected, selected}, 2, 0, 0, 1, 2});
    check(windows.linkedRegions.size() == 4 && windows.model.get(custom) == block("gold_block") &&
              windows.model.parts == court.parts && !compareCopies(windows.model, four).total(),
          "matching windows, local corner and orientations retained");
    for (int i = -1; i < four.copies.size(); ++i)
        check(windows.model.get(at(i, pane)) == glass && windows.model.get(at(i, pane + dirs[0])) == glass,
              "both panes in each local orientation");
    check(siteContext(windows.model)->protectedAreas == survey->protectedAreas &&
              siteContext(windows.model)->terrain.get({23, 67, 41}) == block("mossy_stone_bricks") &&
              !windows.model.get({23, 67, 41}),
          "protected monument unchanged");
    e.load(court);
    e.apply("Widen linked windows", [&] { adoptGeometry(w, windows.model); });
    replay(court, windows.model, "windows");
    // Keep both landings at the surveyed terrace levels. Revising the rising
    // centerline must still leave a continuous two-block-clear walking route.
    e.use(block("stone_bricks"));
    auto editRoad = [&](QString label, QString points) {
        QString error;
        bool submitted = false;
        QTimer timer;
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            if (d->objectName() != "modelDialog") {
                error = "Unexpected prompt during approach revision " + d->windowTitle();
                d->reject();
                return;
            }
            if (points.isEmpty()) {
                auto saved = d->findChild<QComboBox *>("modelSaved");
                saved->setCurrentIndex(saved->findText(label));
                d->findChild<QSpinBox *>("modelLift")->setValue(2);
            } else {
                d->findChild<QComboBox *>("modelPreset")->setCurrentIndex(5);
                d->findChild<QPushButton *>("modelReset")->click();
                d->findChild<QComboBox *>("modelMode")->setCurrentIndex(1);
                d->findChild<QSpinBox *>("modelWidth")->setValue(3);
                d->findChild<QLineEdit *>("modelName")->setText(label);
                d->findChild<QPlainTextEdit *>("modelPath")->setPlainText(points);
                if (label == "Approach") {
                    d->findChild<QCheckBox *>("modelSmooth")->click();
                    d->findChild<QCheckBox *>("modelSteps")->click();
                    for (int end = 0; end < 2; ++end) {
                        auto box = d->findChild<QComboBox *>(end ? "modelJoinEnd" : "modelJoin");
                        auto link = end ? "Link Upper landing" : "Link Lower landing";
                        box->setCurrentIndex(box->findText(link, Qt::MatchContains));
                    }
                }
            }
            auto apply = d->findChild<QPushButton *>("modelApply");
            if (!apply->isEnabled()) {
                error = d->findChild<QLabel *>("modelSummary")->text();
                d->reject();
                return;
            }
            submitted = true;
            apply->click();
        });
        timer.start(1);
        showModeling(e);
        check(submitted && error.isEmpty(), label + " " + error);
    };
    editRoad("Lower landing", "12 61 1\n18 61 1");
    editRoad("Upper landing", "12 64 45\n18 64 45");
    editRoad("Approach", "12 61 1\n8 61 9\n7 62 12\n7 63 28\n7 64 37\n12 64 45");
    auto walk = [&](int raise) {
        auto read = [&](Pos p) { return siteBlock(w, survey.get(), p); };
        auto path = traceRoute(read, {{4, 60, 0}, {18, 68, 46}}, {18, 62, 1}, {18, 65, 45});
        check(path.length > 44 && !path.obstacle && path.stairs >= 3 + 2 * raise,
              "landing-to-landing route " + path.reason);
        check(w.get({7, 63 + raise, 28}) && w.get(custom) == block("gold_block") &&
                  w.parts == windows.model.parts && !compareCopies(w, four).total(),
              "approach grade and four linked wings");
        windows.model.visit(windows.model.bounds(), [&](Pos p, Id id) {
            check(w.get(p) == id, "corner and widened windows stay unchanged");
        });
        survey->protectedAreas.first().each([&](Pos p) {
            check(read(p) == survey->terrain.get(p) && !w.get(p) && !w.intent.clears(p),
                  "approach avoids the entire protected monument");
        });
    };
    walk(0);
    auto approach = metadata::snapshot(w);
    e.load(loadProjectBytes(projectBytes(w)));
    editRoad("Approach", {});
    walk(2);
    replay(approach, metadata::snapshot(w), "raised-approach");
    walk(2);
    e.load({});
}
