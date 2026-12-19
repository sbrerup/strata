#include "alternatives.h"
#include "editor.h"
#include "district.h"

void alternativeChecks(Editor &editor) {
    auto check = [](bool pass, const char *label) {
        if (!pass)
            fail(QString("Alternative test failed: ") + label);
    };
    auto &w = editor.w;
    editor.load(World{});
    Box floor{{0, 0, 0}, {6, 0, 4}};
    floor.each([&](Pos p) { w.put(p, block("diamond_block")); });
    editor.setSelection(floor);
    auto use = [&](auto fn) {
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            seen = d->objectName() == "alternativesDialog";
            if (seen)
                fn(*d);
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        showAlternatives(editor);
        check(seen, "dialog");
    };
    QString proposal =
        R"({"format":"strata-option-1","type":"floor","shape":"border","material":"minecraft:stone","trim":"minecraft:bricks"})";
    bool refused = false, reviewed = false, price = false, route = false;
    use([&](QDialog &d) {
        auto tabs = d.findChild<QTabWidget *>("analysisTabs");
        auto priceField = d.findChild<QDoubleSpinBox *>("minecraft:diamond_block");
        priceField->setValue(10.);
        auto table = d.findChild<QTableWidget *>("alternativeRows");
        price = table->item(1, 5)->text() == "-90.0%" &&
                d.findChild<QLabel *>("targetCost")->text().contains("245.00");
        tabs->setCurrentIndex(2);
        d.findChild<QPushButton *>("analyzeRoute")->click();
        auto summary = d.findChild<QLabel *>("routeSummary")->text();
        route = summary.contains("10 horizontal steps") && summary.contains("35 usable floor") &&
                summary.contains("34 of 35");
        tabs->setCurrentIndex(3);
        auto input = d.findChild<QPlainTextEdit *>("proposalJson");
        auto review = d.findChild<QPushButton *>("reviewProposal");
        input->setPlainText(QString(proposal).replace("minecraft:stone", "minecraft:command_block"));
        review->click();
        refused = tabs->currentIndex() == 3 && !d.findChild<QLabel *>("proposalStatus")->text().isEmpty();
        input->setPlainText(proposal.left(proposal.size() - 1) + ",\"x\":123}");
        review->click();
        refused = refused && tabs->currentIndex() == 3;
        input->setPlainText(proposal);
        review->click();
        reviewed = tabs->currentIndex() == 0 && table->currentRow() == 2 &&
                   d.findChild<QComboBox *>("alternativeMaterial")->currentText() == "minecraft:stone";
    });
    check(price && route, "cost, target and open route");
    check(reviewed && refused && !w.revision && w.extensions.empty() && w.get({}) == block("diamond_block"),
          "strict proposal review without edits");
    use([&](QDialog &d) {
        auto tabs = d.findChild<QTabWidget *>("analysisTabs");
        tabs->setCurrentIndex(3);
        d.findChild<QPlainTextEdit *>("proposalJson")->setPlainText(proposal);
        d.findChild<QPushButton *>("reviewProposal")->click();
        d.findChild<QComboBox *>("alternativeTrim")->setCurrentText("minecraft:granite");
        d.findChild<QDoubleSpinBox *>("minecraft:diamond_block")->setValue(10);
        d.findChild<QPushButton *>("export")->click();
    });
    check(w.get({}) == block("granite") && w.get({1, 0, 1}) == block("stone") &&
              w.extensions.value("UnitPrices").at("minecraft:diamond_block").asDouble() == 10.,
          "edit then apply");
    w.undo();
    check(w.get({}) == block("diamond_block") && !w.extensions.contains("UnitPrices"),
          "undo prices and geometry");
    use([&](QDialog &d) {
        d.findChild<QComboBox *>("alternativeMode")->setCurrentIndex(0);
        d.findChild<QPushButton *>("export")->click();
    });
    check(w.bounds().size() == Pos(7, 4, 5) && stateDefaults(w.get({})).value("facing") == "east",
          "roof elevation");
    w.undo();
    for (int z = 0; z < 5; z++)
        w.put({3, 1, z}, block("stone"));
    editor.setSelection(Box({}, {6, 3, 4}));
    auto analyze = [&](QDialog &d) {
        d.findChild<QTabWidget *>("analysisTabs")->setCurrentIndex(2);
        d.findChild<QPushButton *>("analyzeRoute")->click();
        route = d.findChild<QLabel *>("routeSummary")->text().startsWith("Route found");
    };
    use(analyze);
    check(!route, "reject inaccessible route");
    w.put({3, 1, 2}, block("oak_stairs[facing=east]"));
    for (int x = 4; x <= 6; x++)
        w.put({x, 1, 2}, block("stone"));
    use([&](QDialog &d) {
        d.findChild<QSpinBox *>("EndY")->setValue(2);
        d.findChild<QSpinBox *>("EndZ")->setValue(2);
        analyze(d);
    });
    check(route, "walk up oriented stairs");
    auto stairs = traceRoute([&](Pos p) { return w.get(p); }, *w.selection, {0, 1, 0}, {6, 2, 2});
    showRoute(editor, stairs);
    check(editor.v->routeUncertain.contains({3, 1, 2}), "partial stair marked in the model");
    w.put({3, 3, 2}, block("stone"));
    use([&](QDialog &d) {
        d.findChild<QSpinBox *>("EndY")->setValue(2);
        d.findChild<QSpinBox *>("EndZ")->setValue(2);
        analyze(d);
    });
    check(!route, "blocked stair headroom");
    // The published street is at Z=2. A1's first upper landing is east of
    // the ladder. A locked obstruction just inside leaves the street clear.
    editor.load(loadFile(":/trials/waterfront.strata"));
    Pos street(5, 1, 2), landing(4, 5, 8), threshold(5, 1, 5), rung(3, 3, 8), barrel(5, 1, 6);
    Box scope({2, 0, 2}, {8, 6, 11});
    auto walk = [&](WalkOptions options) {
        auto site = siteContext(w);
        return traceRoute([&](Pos p) { return siteBlock(w, site.get(), p); }, scope, street, landing,
                          options);
    };
    auto open = walk({});
    check(open.length >= 0 && open.vertical == 4 && open.path.first() == street &&
              open.path.last() == landing && open.path.contains(threshold) && open.path.contains(rung),
          "A1 door to upper landing");
    auto closed = walk({false, true});
    check(closed.length < 0 && closed.obstacle == threshold, "closed doorway");
    check(walk({true, false}).length < 0, "disable ladder");
    editor.setSelection(scope);
    auto configure = [&](QDialog &d) {
        for (auto key : {QString("Start"), QString("End")}) {
            auto pos = key == "Start" ? street : landing;
            for (int i = 0; i < 3; i++)
                d.findChild<QSpinBox *>(key + QString("XYZ").mid(i, 1))->setValue(pos[i]);
        }
    };
    use([&](QDialog &d) {
        configure(d);
        analyze(d);
        d.findChild<QPushButton *>("showRoute")->click();
    });
    check(route && editor.v->routePath == open.path && !editor.v->routeObstacle, "trace on model");
    use([&](QDialog &d) {
        configure(d);
        d.findChild<QCheckBox *>("routeDoors")->setChecked(false);
        analyze(d);
        d.findChild<QPushButton *>("showRoute")->click();
    });
    check(!route && editor.v->routeObstacle == threshold, "show stopped approach");
    for (auto p : {barrel, barrel + dirs[2]})
        w.put(p, block("barrel"));
    protectSite(w, {barrel, barrel + dirs[2]}, true);
    auto stopped = walk({});
    check(stopped.length < 0 && stopped.obstacle == barrel && stopped.path.last() == threshold &&
              stopped.reason.contains("barrel"),
          "fail at protected barrels");
    bool separate = false;
    QTimer::singleShot(0, &editor, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        auto table = d->findChild<QTableWidget *>("districtTable");
        if (table && table->rowCount() == 52 && table->columnCount() == 6) {
            table->setCurrentCell(12, 0);
            separate = table->item(12, 4)->text() == "Clear" && table->item(12, 5)->text() == "Blocked" &&
                       table->item(13, 5)->text() == "Reachable" &&
                       d->findChild<QLabel *>("districtAccess")->text().contains("5, 1, 6") &&
                       !d->findChild<QPushButton *>("districtApply")->isEnabled();
            d->findChild<QPushButton *>("districtTrace")->click();
        }
        if (d->isVisible())
            d->reject();
    });
    showDistrict(editor);
    check(separate && editor.v->routeObstacle == barrel && editor.v->routePath.last() == threshold &&
              w.get(barrel) == block("barrel"),
          "exterior report distinct from failed interior access");
    editor.load(World{});
}
