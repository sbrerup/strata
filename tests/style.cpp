#include "style.h"
#include "editor.h"
#include "metadata.h"

void styleChecks(Editor &editor) {
    auto check = [](bool pass, const char *label) {
        if (!pass)
            fail(QString("Style test failed: ") + label);
    };
    editor.load(World{});
    auto &w = editor.w;
    auto use = [&](int action, auto fn, bool changes = true) {
        auto rev = w.revision;
        QTimer timer;
        timer.setSingleShot(true);
        bool seen = false;
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            seen = d->objectName() == "styleDialog";
            if (seen) {
                d->findChild<QComboBox *>("styleAction")->setCurrentIndex(action);
                fn(*d);
                d->findChild<QPushButton *>("export")->click();
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        showStyle(editor);
        check(seen && (changes == (w.revision != rev)), "apply action");
    };
    Box panel{{-10, 0, 0}, {-8, 1, 0}};
    panel.each([&](Pos p) { w.put(p, block(p.x == -9 ? "blue_stained_glass" : "oak_log")); });
    editor.setSelection(panel);
    use(0, [](QDialog &d) {
        d.findChild<QCheckBox *>("captureBay")->setChecked(true);
        d.findChild<QLineEdit *>("styleName")->setText("Harbour");
    });
    check(w.extensions.contains("Style"), "save panel");
    editor.setSelection(Box({0, 0, 0}, {8, 4, 8}));
    use(1, [](QDialog &d) {
        d.findChild<QSpinBox *>("styleCount")->setValue(20);
        d.findChild<QSpinBox *>("styleSeed")->setValue(31);
    });
    check(w.parts.size() == 20 && w.get({2, 1, 0}) == block("blue_stained_glass"), "captured window appears");
    Set footprints;
    for (const auto &part : std::as_const(w.parts)) {
        auto size = part.source.size();
        footprints.insert({size.x, 0, size.z});
        check(w.get(part.source.lo + Pos(0, 1, 0)) == block("dark_oak_log"), "shared trim");
    }
    check(footprints.size() == 20, "distinct footprints");
    auto originalCount = w.count;
    auto first = w.parts.first().source;
    editor.setSelection(first);
    use(1, [](QDialog &) {}, false);
    check(w.count == originalCount && w.parts.size() == 20, "overlap blocked");
    Pos custom{0, 1, 0};
    w.put(custom, block("gold_block"));
    w.put({0, 2, 0}, 0);
    // Older kits did not store explicit filters. Reopening must keep the same
    // seeded weathering, including when a shared material changes.
    auto &savedKit = w.extensions["Style"]["Kits"].list.front();
    for (auto key : {"MinY", "MaxY", "MinFaces", "Weighted", "Adjacent"})
        savedKit.fields.erase(key);
    editor.load(loadProjectBytes(projectBytes(w)));
    use(2, [](QDialog &d) { d.findChild<QLineEdit *>("Trim")->setText("birch_log"); });
    check(w.get(custom) == block("gold_block") && !w.get({0, 2, 0}), "preserve manual edits and deletions");
    for (const auto &part : std::as_const(w.parts))
        check(w.get(part.source.lo + Pos(0, 3, 0)) == block("birch_log"), "update every shared trim");
    w.undo();
    check(w.get({0, 3, 0}) == block("dark_oak_log"), "undo shared update");
    w.undo(true);
    editor.setSelection({});
    use(1, [](QDialog &d) {
        d.findChild<QSpinBox *>("styleX")->setValue(200);
        d.findChild<QSpinBox *>("styleY")->setValue(0);
        d.findChild<QSpinBox *>("styleZ")->setValue(0);
    });
    check(w.parts.size() == 40, "saved batch rules");
    for (int i = 1; i < 20; i++) {
        const auto a = w.parts.at(i).source, b = w.parts.at(i + 20).source;
        check(a.size() == b.size(), "replay dimensions");
        a.each([&](Pos p) { check(w.get(p) == w.get(p - a.lo + b.lo), "replay geometry"); });
    }
    editor.setSelection(first);
    use(3, [](QDialog &) {});
    use(2, [](QDialog &d) { d.findChild<QLineEdit *>("Trim")->setText("spruce_log"); });
    check(w.get({0, 3, 0}) == block("birch_log") && w.get({200, 3, 0}) == block("spruce_log"),
          "detach selected building");
    for (int i = 1; i < 10; i++) {
        editor.setSelection(Box({0, i * 20, 0}, {8, i * 20 + 5, 8}));
        use(1, [&](QDialog &d) {
            d.findChild<QComboBox *>("generator")->setCurrentIndex(i);
            d.findChild<QSpinBox *>("styleCount")->setValue(1);
        });
    }
    check(w.parts.size() == 49, "all generators");
    // Rules use local positions and the unweathered neighbors. A hand edit
    // between refreshes must stay independent of the regenerated material.
    editor.load(World{});
    use(0, [](QDialog &d) {
        d.findChild<QSpinBox *>("styleAmount")->setValue(100);
        d.findChild<QCheckBox *>("styleWeighted")->setChecked(false);
        d.findChild<QSpinBox *>("styleMinY")->setValue(1);
        d.findChild<QSpinBox *>("styleMaxY")->setValue(1);
        d.findChild<QSpinBox *>("styleMinFaces")->setValue(2);
        d.findChild<QLineEdit *>("styleAdjacent")->setText("dark_oak_log");
    });
    Pos at{10, 65, 20};
    editor.setSelection(Box(at, at + Pos(8, 4, 0)));
    use(1, [](QDialog &d) { d.findChild<QComboBox *>("generator")->setCurrentIndex(1); });
    auto moss = block("mossy_stone_bricks"), wall = block("stone_bricks");
    check(w.get(at + Pos(1, 1, 0)) == moss && w.get(at + Pos(7, 1, 0)) == moss &&
              w.get(at + Pos(2, 1, 0)) == wall && w.get(at + Pos(1, 2, 0)) == wall,
          "height and touching material rule");
    w.put(at + Pos(7, 1, 0), block("gold_block"));
    editor.load(loadProjectBytes(projectBytes(w)));
    bool restored = false;
    use(2, [&](QDialog &d) {
        auto exposed = d.findChild<QSpinBox *>("styleMinFaces");
        restored = exposed->value() == 2 && d.findChild<QSpinBox *>("styleMaxY")->value() == 1 &&
                   !d.findChild<QCheckBox *>("styleWeighted")->isChecked() &&
                   d.findChild<QLineEdit *>("styleAdjacent")->text() == "dark_oak_log";
        exposed->setValue(3);
    });
    check(restored && w.get(at + Pos(1, 1, 0)) == wall && w.get(at + Pos(7, 1, 0)) == block("gold_block"),
          "persist exposure rule and retain custom detail");
    w.undo();
    check(w.get(at + Pos(1, 1, 0)) == moss, "undo weathering rule");

    editor.load(World{});
    Box bay{{-5, 0, 0}, {-5, 1, 0}};
    w.put(bay.lo, block("oak_stairs[facing=north,half=top]"));
    w.put(bay.hi, block("torch"));
    editor.setSelection(bay);
    use(0, [](QDialog &) {});
    editor.setSelection(Box({}, {8, 3, 8}));
    use(1, [](QDialog &) {});
    check(stateDefaults(w.get({8, 1, 1})).value("facing") == "east" && w.get({8, 2, 1}) == block("torch"),
          "rotate captured stairs and support a torch");
    w.put(bay.lo, block("oak_stairs[facing=north,half=bottom]"));
    editor.setSelection(bay);
    use(2, [](QDialog &d) { d.findChild<QCheckBox *>("captureBay")->setChecked(true); }, false);
    check(stateDefaults(w.get({8, 1, 1})).value("half") == "top",
          "reject a revision that loses torch support");
    editor.load(World{});
}
