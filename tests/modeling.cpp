#include "editor.h"
#include "modeling.h"
#include "site.h"
#include <QTest>

void modelingChecks(Editor &e) {
    auto check = [](bool pass, QString message) {
        if (!pass)
            fail("Modeling check failed · " + message);
    };
    auto edit = [&](auto fn) {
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
            if (seen || d->objectName() != "modelDialog") {
                error = "Unexpected prompt " + d->windowTitle();
                d->reject();
                return;
            }
            seen = true;
            try {
                fn(*d);
            } catch (const std::exception &ex) {
                error = ex.what();
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(1);
        showModeling(e);
        timer.stop();
        check(seen && error.isEmpty(), error);
    };
    auto saved = [](QDialog &d) { d.findChild<QComboBox *>("modelSaved")->setCurrentIndex(1); };
    auto path = [](QDialog &d, QString text) {
        d.findChild<QPlainTextEdit *>("modelPath")->setPlainText(text);
    };
    auto create = [&](QDialog &d) {
        auto apply = d.findChild<QPushButton *>("modelApply");
        check(apply->isEnabled(), d.findChild<QLabel *>("modelSummary")->text());
        apply->click();
    };
    e.load(World{});
    e.v->layer(0, false);
    auto &w = e.w;
    auto brick = block("stone_bricks"), gold = block("gold_block");
    e.use(brick);
    edit([&](QDialog &d) {
        path(d, "0 1 0\n0 2 4\n5 3 8");
        d.findChild<QLineEdit *>("modelName")->setText("Curved approach");
        d.findChild<QCheckBox *>("modelSmooth")->click();
        create(d);
    });
    check(w.get({0, 1, 0}) == brick && w.get({5, 3, 8}) == brick && w.count > 40, "swept sloping road");
    const auto original = w.count;
    w.undo();
    check(!w.count && !w.extensions.contains("Modeling"), "undo removes path and record");
    w.undo(true);
    check(w.count == original, "redo road");
    w.put({0, 1, 0}, gold);
    w.put({1, 1, 0}, 0);
    e.load(loadProjectBytes(projectBytes(w)));
    edit([&](QDialog &d) {
        saved(d);
        check(d.findChild<QLineEdit *>("modelName")->text() == "Curved approach" &&
                  d.findChild<QCheckBox *>("modelSmooth")->isChecked(),
              "reopen path settings");
        d.findChild<QSpinBox *>("modelLift")->setValue(2);
        create(d);
    });
    check(w.get({0, 1, 0}) == gold && !w.get({1, 1, 0}) && !w.get({5, 3, 8}) && w.get({5, 5, 8}) == brick,
          "raising restores original terrain, preserving hand edits");
    w.undo();
    check(w.get({5, 3, 8}) == brick && !w.get({5, 5, 8}), "undo revised path");
    w.undo(true);
    edit([&](QDialog &d) {
        saved(d);
        d.findChild<QPushButton *>("detachModel")->click();
    });
    check(!w.extensions.contains("Modeling") && w.get({5, 5, 8}) == brick, "detach preserves geometry");

    e.load(World{});
    e.use(brick);
    w.put({0, 0, 2}, gold);
    auto arch = [&](QDialog &d) {
        path(d, "0, 0, 0\n0, 0, 4");
        d.findChild<QComboBox *>("modelPreset")->setCurrentIndex(2);
        d.findChild<QPushButton *>("modelReset")->click();
        create(d);
    };
    edit(arch);
    check(w.get({0, 0, 2}) == gold && w.get({0, 6, 2}) == brick && w.get({4, 0, 0}) == brick,
          "arch with clear opening");
    edit([&](QDialog &d) {
        saved(d);
        auto pad = d.findChild<QWidget *>("modelProfile");
        QTest::mouseClick(pad, Qt::LeftButton, {}, pad->rect().center());
        create(d);
    });
    check(w.get({0, 3, 2}) == brick, "paint profile by hand");

    e.load(World{});
    e.use(block("oak_log[axis=x]"));
    edit([&](QDialog &d) {
        path(d, "0 0 0\n5 0 0");
        d.findChild<QSpinBox *>("modelWidth")->setValue(1);
        create(d);
    });
    check(w.count == 6 && stateDefaults(w.get({3, 0, 0})).value("axis") == "z", "turn directional profiles");

    auto route = [&](QDialog &d, int kind, QString points) {
        path(d, points);
        d.findChild<QComboBox *>("modelPreset")->setCurrentIndex(kind);
        d.findChild<QPushButton *>("modelReset")->click();
    };
    auto consent = [](QDialog &d) { d.findChild<QCheckBox *>("modelReplace")->click(); };
    auto summary = [](QDialog &d) { return d.findChild<QLabel *>("modelSummary")->text(); };
    e.load(World{});
    e.use(brick);
    edit([&](QDialog &d) {
        route(d, 5, "0 1 0\n0 1 5\n0 1 10");
        create(d);
    });
    edit([&](QDialog &d) {
        route(d, 5, "9 4 5\n10 1 5");
        d.findChild<QComboBox *>("modelJoin")->setCurrentIndex(2);
        check(d.findChild<QPlainTextEdit *>("modelPath")->toPlainText().startsWith("0, 1, 5"),
              "snap crossing");
        d.findChild<QSpinBox *>("modelWidth")->setValue(7);
        create(d);
    });
    check(w.get({10, 1, 8}) == brick && w.get({0, 1, 5}) == brick && w.get({1, 1, 10}) == brick,
          "joined roads");
    e.load(loadProjectBytes(projectBytes(w)));
    edit([&](QDialog &d) {
        auto choices = d.findChild<QComboBox *>("modelSaved");
        choices->setCurrentIndex(choices->findText("Path 1"));
        d.findChild<QSpinBox *>("modelLift")->setValue(3);
        create(d);
    });
    check(w.get({0, 1, 5}) == brick && w.get({0, 4, 5}) == brick && !w.get({0, 1, 10}),
          "revising a path preserves shared crossing cells");
    // Unlike a one-time snap, a linked arm follows its parent through grade
    // edits. Editing the parent and rebuilding its dependents is one undo.
    e.load(World{});
    e.use(brick);
    auto select = [](QDialog &d, QString name) {
        auto choices = d.findChild<QComboBox *>("modelSaved");
        choices->setCurrentIndex(choices->findText(name));
    };
    auto link = [&](QDialog &d, QString which, QString target) {
        auto joints = d.findChild<QComboBox *>(which);
        auto index = joints->findText("Link " + target, Qt::MatchContains);
        check(index > 0, "linked endpoint choice");
        joints->setCurrentIndex(index);
    };
    edit([&](QDialog &d) {
        route(d, 5, "0 1 0\n0 1 5\n0 1 10");
        create(d);
    });
    edit([&](QDialog &d) {
        route(d, 5, "9 4 5\n10 1 5");
        link(d, "modelJoin", "Path 1  ·  2");
        create(d);
    });
    w.put({9, 1, 6}, gold);
    e.load(loadProjectBytes(projectBytes(w)));
    edit([&](QDialog &d) {
        select(d, "Path 1");
        d.findChild<QSpinBox *>("modelLift")->setValue(2);
        check(summary(d).contains("Also revises Path 2"), "preview linked grade");
        create(d);
    });
    check(w.get({0, 3, 5}) == brick && !w.get({0, 1, 5}) && w.get({5, 2, 5}) == brick &&
              w.get({10, 1, 5}) == brick && w.get({9, 1, 6}) == gold,
          "joint moves, old crossing clears, far landing and override preserved");
    w.undo();
    check(w.get({0, 1, 5}) == brick && w.get({5, 1, 5}) == brick, "undo linked paths");
    w.undo(true);
    e.load(loadProjectBytes(projectBytes(w)));
    edit([&](QDialog &d) {
        select(d, "Path 1");
        path(d, "0 1 0\n0 1 10");
        check(summary(d).contains("Disconnected joint") &&
                  !d.findChild<QPushButton *>("modelApply")->isEnabled(),
              "removing the crossing blocks the linked revision");
    });
    edit([&](QDialog &d) {
        select(d, "Path 1");
        link(d, "modelJoinEnd", "Path 2  ·  2");
        check(summary(d).contains("cycle") && !d.findChild<QPushButton *>("modelApply")->isEnabled(),
              "reject circular dependencies");
    });
    e.load(World{});
    e.use(brick);
    edit([&](QDialog &d) {
        route(d, 6, "0 0 0\n0 0 5\n5 0 5");
        create(d);
    });
    check(stateDefaults(w.get({0, 1, 5})).value("shape") == "north_east" &&
              stateDefaults(w.get({3, 1, 5})).value("shape") == "east_west",
          "rail corners");
    e.load(World{});
    e.use(brick);
    edit([&](QDialog &d) {
        route(d, 6, "0 0 0\n8 2 0");
        create(d);
    });
    check(stateDefaults(w.get({1, 1, 0})).value("shape") == "ascending_east", "sloped railway");
    e.load(World{});
    e.use(brick);
    w.put({0, 6, 3}, gold);
    edit([&](QDialog &d) {
        route(d, 7, "0 4 0\n0 4 10");
        check(summary(d).contains("1 blocked") && !d.findChild<QPushButton *>("modelApply")->isEnabled(),
              "bridge clearance");
        consent(d);
        create(d);
    });
    check(w.get({0, 3, 8}) != 0 && w.get({3, 5, 4}) == brick && w.get({0, 6, 3}) == gold,
          "pier, guard and obstruction");
    e.load(World{});
    e.use(brick);
    edit([&](QDialog &d) {
        route(d, 7, "0 4 0\n78 4 0\n156 4 0");
        d.findChild<QSpinBox *>("modelBays")->setValue(12);
        d.findChild<QCheckBox *>("modelFixed")->click();
        check(summary(d).contains("12 bays") && summary(d).contains("Fixed abutments"), "bridge controls");
        create(d);
    });
    for (int x = 0; x <= 156; ++x)
        check(bool(w.get({x, 3, 0})) == (x % 13 == 0), "twelve equal bays");
    e.load(loadProjectBytes(projectBytes(w)));
    edit([&](QDialog &d) {
        saved(d);
        check(d.findChild<QSpinBox *>("modelBays")->value() == 12 &&
                  d.findChild<QCheckBox *>("modelFixed")->isChecked(),
              "bridge settings survive reopening");
        d.findChild<QSpinBox *>("modelWidth")->setValue(9);
        d.findChild<QSpinBox *>("modelLift")->setValue(2);
        create(d);
    });
    check(w.get({0, 4, 0}) == brick && w.get({156, 4, 0}) == brick && w.get({78, 6, 0}) == brick &&
              w.get({78, 7, 4}) == brick,
          "raising and widening the deck leaves both abutments in place");
    e.load(World{});
    e.use(brick);
    Box({-3, 0, 0}, {3, 5, 5}).each([&](Pos p) { w.put(p, block("stone")); });
    edit([&](QDialog &d) {
        route(d, 8, "0 0 0\n0 0 5");
        consent(d);
        create(d);
    });
    check(!w.get({0, 2, 2}) && w.get({0, 4, 2}) == brick && w.get({0, 5, 2}) == block("stone"),
          "bounded tunnel bore");
    for (int kind : {9, 10}) {
        e.load(World{});
        e.use(brick);
        edit([&](QDialog &d) {
            route(d, kind, "0 5 0\n0 5 9");
            d.findChild<QSpinBox *>("modelWidth")->setValue(7);
            check(summary(d).contains("spill risks"), "open canal ends flagged");
            consent(d);
            create(d);
        });
        check(w.get({2, 6, 3}) == block("water") && w.get({3, 6, 3}) == brick &&
                  bool(w.get({0, 4, 8})) == (kind == 10),
              "channel banks and aqueduct support");
    }

    World terrain, project;
    Box({-2, 0, 0}, {2, 0, 4}).each([&](Pos p) { terrain.put(p, block("dirt")); });
    const Pos slope(0, 3, 2), locked(1, 2, 2);
    terrain.put(slope, block("dirt"));
    terrain.put(locked, gold);
    attachSite(project, terrain, terrain.bounds().lo);
    protectSite(project, Box(locked, locked), true);
    e.load(std::move(project));
    e.use(brick);
    auto grade = [&](QDialog &d) {
        path(d, "0 2 0\n0 2 4");
        d.findChild<QComboBox *>("modelMode")->setCurrentIndex(1);
        check(!d.findChild<QPushButton *>("modelApply")->isEnabled(), "grade needs excavation consent");
        d.findChild<QCheckBox *>("modelReplace")->click();
    };
    edit(grade);
    check(!w.count && !w.intent.clears(slope), "cancel grade without writes");
    edit([&](QDialog &d) {
        grade(d);
        create(d);
    });
    check(w.get({0, 2, 2}) == brick && w.get({0, 1, 2}) == block("dirt") && w.intent.clears(slope) &&
              !w.get(locked),
          "grade cuts, fills and skips protected cells");
    e.load(loadProjectBytes(projectBytes(w)));
    edit([&](QDialog &d) {
        saved(d);
        d.findChild<QSpinBox *>("modelLift")->setValue(2);
        auto replace = d.findChild<QCheckBox *>("modelReplace");
        if (replace->isVisible())
            replace->click();
        create(d);
    });
    auto site = siteContext(w);
    check(w.get({0, 4, 2}) == brick && siteBlock(w, site.get(), locked) == gold && !w.intent.clears(slope) &&
              siteBlock(w, site.get(), slope) == block("dirt"),
          "reopened grade returns old cuts to survey");
    e.load(World{});
}
